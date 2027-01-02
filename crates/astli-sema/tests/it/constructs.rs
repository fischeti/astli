//! Generates `docs/constructs.md`, the constructs sema models and those it
//! does not, and fails if what is checked in differs. `UPDATE_EXPECT=1`
//! writes it.
//!
//! What there is to list is read from the source: the variants of the HIR's
//! enums, and the system functions the elaboration matches by name. The
//! tables here give each its name and its clause of IEEE 1800-2023, so one
//! added to the source without a row fails, and so does a row for one that
//! is gone.
//!
//! A construct sema does not model has an example instead, which is lowered
//! and elaborated: it must leave that construct unread, and what it leaves
//! unknown is what the list says. Which syntax lowering leaves opaque is
//! written nowhere, so every case of this crate and of the parser's is held
//! to the list too, and the corpus where it is there.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::typed::TypedBody;
use astli_sema::{
    Built, Construct, Design, Elaboration, Hir, Holds, Member, Reason, SymbolKind, SymbolRef, lower,
};
use astli_syntax::SyntaxKind::*;
use astli_testing::snapshots;
use expect_test::expect_file;
use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use rayon::prelude::*;

/// An enum of the HIR, what it holds, and a row for each of its variants:
/// the variant, its name and its clauses. The name stays when the variant is
/// renamed. A variant that is no construct of the language has no clause.
type Kind = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str, &'static str)],
);

const KINDS: &[Kind] = &[
    (
        "Member",
        "What stands in a scope.",
        &[
            ("Declare", "declaration, by its `SymbolKind`", ""),
            ("Import", "package import or export", "26.3, 26.6"),
            ("Assign", "continuous assignment", "10.3"),
            ("Process", "process", "9.2, 16.4.3, 16.14.5"),
            ("GenerateIf", "generate if", "27.5"),
            ("GenerateCase", "generate case", "27.5"),
            ("GenerateFor", "generate loop", "27.4"),
            ("Generate", "generate block", "27.3"),
            ("Bind", "bind directive", "23.11"),
            ("Defparam", "defparam", "23.10.1"),
            ("Alias", "net alias", "10.11"),
            ("DefaultDisable", "default disable iff", "16.15"),
            ("DefaultClocking", "default clocking", "14.12"),
            ("ElaborationTask", "elaboration severity task", "20.10.1"),
            ("Opaque", "region not read", ""),
        ],
    ),
    (
        "SymbolKind",
        "What a name is declared as.",
        &[
            (
                "Definition",
                "module, interface, program, package, checker or UDP",
                "17.2, 23.2, 24.3, 25.3, 26.2, 29.3",
            ),
            ("Class", "class", "8.3, 8.26"),
            ("Port", "port or formal argument", "13.5, 23.2.2"),
            ("Parameter", "parameter", "6.20"),
            ("Net", "net", "6.7"),
            ("Variable", "variable", "6.8"),
            ("Genvar", "genvar", "27.4"),
            ("Typedef", "typedef", "6.18"),
            ("Forward", "forward typedef", "6.18, 8.27"),
            ("EnumMember", "enum member", "6.19"),
            ("Subroutine", "function or task", "8.6, 13.3, 13.4, 35.5"),
            (
                "Instance",
                "instance of a definition, a gate or a switch",
                "23.3.2, 28.3, 29.8",
            ),
            ("Block", "named block", "9.3.4, 27.6"),
            ("Label", "statement label", "9.3.5"),
            ("Property", "property or sequence", "16.8, 16.12"),
            ("Constraint", "constraint block", "18.5"),
            ("Let", "let", "11.12"),
            ("Modport", "modport", "25.5"),
            ("Clocking", "clocking block", "14.3"),
            ("Covergroup", "covergroup", "19.3"),
            ("Coverpoint", "cover point or cross", "19.5, 19.6"),
            ("Iterator", "iterator of a `with`", "7.12"),
            ("Other", "name of a region not read", ""),
        ],
    ),
    (
        "TypeKind",
        "A data type as written.",
        &[
            ("Implicit", "implicit data type", "6.7.1, 23.2.2.3"),
            ("Builtin", "keyword type", "6.11, 6.12, 6.16"),
            ("Named", "named type", "6.18, 8.25, 25.9"),
            ("Enum", "enum", "6.19"),
            ("Struct", "struct or union", "7.2, 7.3"),
            ("TypeOf", "type operator", "6.23"),
            ("Matched", "type of a pattern's variable", "12.6"),
            ("Index", "type of a foreach's variable", "12.7.3"),
            ("Opaque", "type not read", ""),
        ],
    ),
    (
        "Dim",
        "A dimension of a type or of an instance array.",
        &[
            ("Range", "range dimension", "7.4"),
            (
                "Single",
                "size, queue or associative dimension",
                "7.4.2, 7.8, 7.10",
            ),
            ("Empty", "dynamic array dimension", "7.5"),
            ("Wildcard", "wildcard index dimension", "7.8.1"),
        ],
    ),
    (
        "StmtKind",
        "A statement, or a constraint in a constraint block.",
        &[
            ("Empty", "null statement", "12.3"),
            (
                "Expr",
                "assignment, call or constraint expression",
                "10.4, 13.5, 18.5",
            ),
            ("Block", "sequential or parallel block", "9.3"),
            ("If", "if statement", "12.4, 12.6.2, 18.5.5, 18.5.6"),
            ("Case", "case statement", "12.5, 12.6.1, 18.16"),
            ("For", "for loop", "12.7.1"),
            ("Foreach", "foreach loop", "12.7.3, 18.5.7"),
            (
                "Loop",
                "while, do while, repeat or forever loop",
                "12.7.2, 12.7.4, 12.7.5, 12.7.6",
            ),
            (
                "Constraint",
                "soft, disable soft, unique or solve",
                "18.5.5, 18.5.10, 18.5.14",
            ),
            ("Timed", "statement under a timing control", "9.4"),
            ("Wait", "wait", "9.4.3, 9.6.1"),
            ("Disable", "disable", "9.6.2, 9.6.3"),
            ("Return", "return", "12.8"),
            ("Break", "break", "12.8"),
            ("Continue", "continue", "12.8"),
            ("Trigger", "event trigger", "15.5.1"),
            (
                "ProceduralAssign",
                "assign, deassign, force or release",
                "10.6",
            ),
            ("Assertion", "immediate or deferred assertion", "16.3, 16.4"),
            (
                "ConcurrentAssertion",
                "concurrent assertion or expect",
                "16.14, 16.17",
            ),
            ("Opaque", "statement not read", ""),
        ],
    ),
    (
        "Timing",
        "A timing control.",
        &[
            ("Delay", "delay or cycle delay", "9.4.1, 14.11"),
            ("Events", "event control", "9.4.2"),
            ("Star", "implicit event list", "9.4.2.2"),
            ("Repeat", "repeat event control", "9.4.5"),
        ],
    ),
    (
        "ExprKind",
        "An expression.",
        &[
            ("Name", "simple name", "5.6"),
            ("System", "system name", "5.6.3"),
            (
                "Keyword",
                "this, super, null, new, $ or a keyword type",
                "6.20.7, 8.4, 8.7, 8.11, 8.15",
            ),
            ("Literal", "number or string literal", "5.7, 5.9"),
            ("Time", "time literal", "5.8"),
            ("Unary", "unary operator or shallow copy", "8.12, 11.4"),
            ("Postfix", "postfix increment or decrement", "11.4.2"),
            ("Binary", "binary operator", "11.4"),
            ("Conditional", "conditional operator", "11.4.11, 12.6.3"),
            ("Select", "bit, part or element select", "7.4.5, 11.5"),
            (
                "Member",
                "member select or hierarchical name",
                "7.2, 8.5, 23.6, 23.7",
            ),
            ("Scoped", "scoped name", "8.23, 26.3"),
            ("Call", "call", "13.5"),
            ("Concat", "concatenation", "10.10, 11.4.12"),
            ("Replication", "replication", "11.4.12.1"),
            ("Stream", "streaming concatenation", "11.4.14"),
            ("Pattern", "assignment pattern", "10.9"),
            ("Cast", "cast", "6.24.1"),
            ("Inside", "set membership", "11.4.13"),
            ("Range", "value range", "11.4.13"),
            ("Assign", "assignment operator", "10.4, 11.3.6, 11.4.1"),
            (
                "With",
                "array method or bins with an expression",
                "7.12, 19.5.1",
            ),
            ("Constrained", "randomize with constraints", "18.7, 18.12"),
            ("Dist", "distribution", "18.5.3"),
            ("Binsof", "binsof", "19.6.1"),
            ("Tagged", "tagged union expression", "11.9"),
            ("Bind", "pattern variable or wildcard", "12.6"),
            ("Type", "data type as an operand", "6.20.3, 20.6"),
            ("Property", "property or sequence operator", "16.7, 16.12"),
            ("Opaque", "expression not read", ""),
            ("Loose", "name in a region not read", ""),
        ],
    ),
    (
        "Property",
        "A property or a sequence an operator builds.",
        &[
            ("Binary", "binary property operator", "16.9, 16.12"),
            ("Unary", "unary property operator", "16.9, 16.12"),
            ("Delay", "sequence delay", "16.7"),
            ("Repetition", "sequence repetition", "16.9.2"),
            ("Match", "sequence match items", "16.10, 16.11"),
            ("If", "property if", "16.12.6"),
            ("Case", "property case", "16.12.16"),
            ("Clocked", "clocked property", "16.13"),
        ],
    ),
];

/// What sema does not model: the construct, its clauses, and a design that
/// uses it, the use itself between `«` and `»`; or none, where no tree the
/// parser makes holds one.
const UNMODELLED: &[(Construct, &str, &str)] = &[
    (
        Construct::Syntax(NETTYPE_DECL),
        "6.6.7",
        "module m; «nettype logic [3:0] bus_t;» endmodule",
    ),
    (
        Construct::Syntax(VOID_KW),
        "6.13",
        "module m; «function void f();» endfunction endmodule",
    ),
    (
        Construct::Syntax(CHANDLE_KW),
        "6.14",
        "module m; «chandle c;» endmodule",
    ),
    (
        Construct::Method,
        "6.16, 7.9, 7.12",
        "module m; localparam string S = \"abc\"; localparam int P = «S.len()»; endmodule",
    ),
    (
        Construct::Syntax(EVENT_KW),
        "6.17",
        "module m; «event e;» endmodule",
    ),
    (
        Construct::Syntax(DOLLAR),
        "6.20.7",
        "module m; localparam P = «$»; endmodule",
    ),
    (
        Construct::Union,
        "7.3",
        "module m; typedef union packed {int a; int b;} u_t; localparam u_t P = «'{a: 1}»; \
         endmodule",
    ),
    (
        Construct::Tagged,
        "7.3.2, 11.9",
        "module m; typedef union tagged {void No; int Yes;} u_t; u_t u = «tagged Yes 5»; \
         localparam u_t P = tagged Yes 5; endmodule",
    ),
    (
        Construct::AssociativeArray,
        "7.8, 7.9.11",
        "module m; localparam int P[string] = «'{\"a\": 1}»; endmodule",
    ),
    (
        Construct::Syntax(INDEX_EXPR),
        "7.10.1",
        "module m; function automatic int f(); int q[$]; q = «q[0:1]»; return 1; endfunction \
         function automatic int g(); int q[$]; return q[0:1]; endfunction \
         localparam int P = f() + g(); endmodule",
    ),
    (
        Construct::Syntax(TERNARY_EXPR),
        "11.4.11",
        "module m; typedef struct packed {int a;} s_t; \
         localparam s_t P = «1'bx ? '{a: 1} : '{a: 2}»; endmodule",
    ),
    (
        Construct::ToleranceRange,
        "11.4.13",
        "module m; localparam bit P = 3 inside {«[8 +/- 2]»}; endmodule",
    ),
    (
        Construct::Stream,
        "11.4.14",
        "module m; localparam byte P [2] = «{<< 8 {16'h1234}}»; endmodule",
    ),
    (
        Construct::Syntax(CALL_EXPR),
        "11.4.14.4",
        "module m; int a [], b []; initial b = {<< 8 {«a with [0 +: 4]»}}; endmodule",
    ),
    (
        Construct::Syntax(LET_DECL),
        "11.12",
        "module m; let next(x) = x + 1; localparam int P = «next(3)»; endmodule",
    ),
    (
        Construct::Syntax(BIND_PATTERN),
        "12.6",
        "module m; int a; initial if (a matches «.n») a = n; endmodule",
    ),
    (
        Construct::Statement,
        "13.4.3",
        "module m; function automatic int f(); «randcase 1: f = 1; endcase» endfunction \
         localparam int P = f(); endmodule",
    ),
    (
        Construct::Syntax(WAIT_ORDER_STMT),
        "15.5.4",
        "module m; event a, b; initial «wait_order (a, b);» endmodule",
    ),
    (
        Construct::Syntax(SEQUENCE_KW),
        "16.8.1",
        "module m; «property p(sequence s);» s; endproperty endmodule",
    ),
    (
        Construct::Syntax(UNTYPED_KW),
        "16.8.1",
        "module m; «property p(untyped s);» s; endproperty endmodule",
    ),
    (
        Construct::Syntax(ARG),
        "16.8.1",
        "module m; logic a, b; sequence s(q); q; endsequence \
         cover property (@(posedge a) s(«posedge a or b»)); endmodule",
    ),
    (
        Construct::Syntax(SEQUENCE_DELAY),
        "16.8.1",
        "module m; logic a, b; sequence s(q); q; endsequence \
         cover property (@(posedge a) s(.q(«a ##1 b»))); endmodule",
    ),
    (
        Construct::Syntax(PROPERTY_KW),
        "16.12.18",
        "module m; «property p(property s);» s; endproperty endmodule",
    ),
    (
        Construct::Syntax(INSTANTIATION),
        "17.3",
        "package p; checker c(a); endchecker endpackage \
         module m; logic a; «p::c u_c (a);» endmodule",
    ),
    (
        Construct::Syntax(BIND_DIRECTIVE),
        "17.3, 23.11",
        "package p; checker c(a); endchecker endpackage \
         module n; logic a; endmodule module m; «bind n p::c u_c (a);» endmodule",
    ),
    (
        Construct::Syntax(RANDSEQUENCE_STMT),
        "18.17",
        "module m; int a; initial «randsequence (main) main : { a = 1; }; endsequence» endmodule",
    ),
    (
        Construct::MethodEvent,
        "19.3",
        "class c; task f(); endtask covergroup cg @@«(begin f)»; endgroup endclass",
    ),
    (
        Construct::CovergroupExtends,
        "19.4.1",
        "class b; covergroup cg; endgroup endclass \
         class c extends b; «covergroup extends cg; endgroup» endclass",
    ),
    (
        Construct::CrossType,
        "19.6.1.3",
        "module m; int a, b; covergroup cg; x: cross a, b { \
         function «CrossQueueType» f(); endfunction } endgroup endmodule",
    ),
    (
        Construct::SystemFunction,
        "20.1",
        "module m; localparam int P = «$countbits(4'b0110, 1'b1)»; \
         real r; initial r = $get_coverage(); endmodule",
    ),
    (
        Construct::FormatSpecifier,
        "21.2.1.1",
        "module m; localparam string P = $sformatf(«\"%m\"»); endmodule",
    ),
    (
        Construct::Include,
        "22.4",
        "module m;\n«`include \"missing.svh\"»\nendmodule",
    ),
    // The parser keeps such a list as a macro call, so none is left.
    (Construct::MacroList, "22.5.1", ""),
    (
        Construct::PortExpression,
        "23.2.2.1",
        "module m («.p({a, b})»); input a, b; endmodule",
    ),
    (
        Construct::Interface,
        "25.3.3",
        "module m («interface bus»); logic a; assign a = bus.a; \
         localparam int P = bus.P; endmodule",
    ),
    (
        Construct::Syntax(ARG_LIST),
        "25.5.4",
        "interface bus; modport m (input «.a()»); endinterface",
    ),
    (
        Construct::InterfaceMethod,
        "25.7.3",
        "interface bus; extern task put(); endinterface \
         module m (bus b); «task b.put(); endtask» endmodule",
    ),
    (
        Construct::Syntax(SPECIFY_BLOCK),
        "30.3",
        "module m (input a, output y); «specify (a => y) = 1; endspecify» endmodule",
    ),
    (
        Construct::Syntax(CONFIG_DECL),
        "33.4",
        "«config c; design m; default liblist work; endconfig»",
    ),
];

/// The clause of each system function the elaboration knows by name.
const SYSTEM: &[(&str, &[&str])] = &[
    ("6.24.2", &["$cast"]),
    (
        "16.9.3",
        &["$sampled", "$rose", "$fell", "$stable", "$changed", "$past"],
    ),
    ("18.13.1", &["$urandom"]),
    ("18.13.2", &["$urandom_range"]),
    ("20.3.1", &["$time"]),
    ("20.3.2", &["$stime"]),
    ("20.3.3", &["$realtime"]),
    (
        "20.5",
        &[
            "$rtoi",
            "$itor",
            "$realtobits",
            "$bitstoreal",
            "$shortrealtobits",
            "$bitstoshortreal",
            "$signed",
            "$unsigned",
        ],
    ),
    ("20.6.1", &["$typename"]),
    ("20.6.2", &["$bits"]),
    ("20.6.3", &["$isunbounded"]),
    (
        "20.7",
        &[
            "$dimensions",
            "$unpacked_dimensions",
            "$left",
            "$right",
            "$low",
            "$high",
            "$increment",
            "$size",
        ],
    ),
    ("20.8.1", &["$clog2"]),
    (
        "20.8.2",
        &[
            "$ln", "$log10", "$exp", "$sqrt", "$pow", "$floor", "$ceil", "$sin", "$cos", "$tan",
            "$asin", "$acos", "$atan", "$atan2", "$hypot", "$sinh", "$cosh", "$tanh", "$asinh",
            "$acosh", "$atanh",
        ],
    ),
    (
        "20.9",
        &[
            "$countbits",
            "$countones",
            "$onehot",
            "$onehot0",
            "$isunknown",
        ],
    ),
    ("20.14.1", &["$random"]),
    (
        "20.14.2",
        &[
            "$dist_uniform",
            "$dist_normal",
            "$dist_exponential",
            "$dist_poisson",
            "$dist_chi_square",
            "$dist_t",
            "$dist_erlang",
        ],
    ),
    ("20.17.1", &["$system"]),
    ("21.3.1", &["$fopen"]),
    ("21.3.3", &["$sformatf"]),
    ("21.3.4.1", &["$fgetc"]),
    ("21.3.4.2", &["$fgets"]),
    ("21.3.4.3", &["$fscanf", "$sscanf"]),
    ("21.3.4.4", &["$fread"]),
    ("21.3.5", &["$ftell"]),
    ("21.3.7", &["$ferror"]),
    ("21.3.8", &["$feof"]),
    ("21.6", &["$test$plusargs", "$value$plusargs"]),
];

const INTRO: &str = "\
<!-- Generated by `crates/astli-sema/tests/it/constructs.rs`; do not edit.
     `UPDATE_EXPECT=1 cargo nextest run -p astli-sema constructs` rewrites it. -->

# Constructs

What `astli-sema` hands a tool built on it, and what it does not model. Such
a tool can give each row an answer of its own, supported, ignored or refused,
and learns from a new row that there is one more to give. Why a gap is there,
and what would close it, is in [`limitations.md`](limitations.md); how
`check` reports one, in [`sema.md`](sema.md#what-check-says-it-does-not-read).

A name stays as long as its construct does, whatever the code calls it, and
is unique in its table. A clause is one of IEEE 1800-2023. A row without one
is no construct of the language: it leads to another table, or to a region
sema did not read.

Two things have no row. Text the parser or the expansion could not read is
an error of its own, and an opaque region that `Holds::Unparsed`. And some
details of what is modelled are dropped without a trace
([limitation](limitations.md#lowering-drops-some-details-without-a-trace)).
";

const MODELLED: &str = "
## Modelled

The kinds of the HIR. One kind may stand for several constructs its keyword
or its operator tells apart, and then names the clause of each.
";

const NOT_MODELLED: &str = "
## Not modelled

What a `Construct` names, as an opaque region or as the reason a type or a
value is unknown, spelled as its `Display` writes it. The example is the
shortest use of one, and the last column what sema leaves unknown there: the
region it did not read, a type, or a value. One with no example is a name no
source gives rise to today.

The parser takes some source that is no SystemVerilog, a part of a construct
missing, without an error: `if ()`, `a.`, `function ; endfunction`. Its region
is a `Construct::Syntax` of whatever kind that is, with no row, so a tool
that refuses what it does not know refuses it too.
";

const SYSTEM_FUNCTIONS: &str = "
## System functions

Those sema knows by name. A value is evaluated where the arguments are
constant, known only when the design runs, or not modelled. Any other system
function has neither a type nor a value, and is the `system function` above.
";

#[test]
fn constructs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = INTRO.to_string();

    let hir = source(&root.join("src/hir.rs"));
    out.push_str(MODELLED);
    for (kind, what, rows) in KINDS {
        let listed: Vec<&str> = rows.iter().map(|(variant, ..)| *variant).collect();
        same(&format!("`{kind}`"), variants(&hir, kind), &listed);
        unique(kind, rows.iter().map(|(_, name, _)| name.to_string()));
        write!(
            out,
            "\n### `{kind}`\n\n{what}\n\n| Name | Variant | Clause |\n| --- | --- | --- |\n"
        )
        .unwrap();
        for (variant, name, clauses) in *rows {
            writeln!(out, "| {name} | `{variant}` | {clauses} |").unwrap();
        }
    }

    let mut named: Vec<String> = (UNMODELLED.iter())
        .filter(|(construct, ..)| !matches!(construct, Construct::Syntax(_)))
        .map(|(construct, ..)| format!("{construct:?}"))
        .collect();
    named.push("Syntax".to_string());
    let named: Vec<&str> = named.iter().map(String::as_str).collect();
    same("`Construct`", variants(&hir, "Construct"), &named);
    unique(
        "Construct",
        UNMODELLED
            .iter()
            .map(|(construct, ..)| construct.to_string()),
    );
    out.push_str(NOT_MODELLED);
    out.push_str("\n| Name | Clause | Example | Left unknown |\n| --- | --- | --- | --- |\n");
    for (construct, clauses, case) in UNMODELLED {
        if case.is_empty() {
            writeln!(out, "| {construct} | {clauses} | none | |").unwrap();
            continue;
        }
        let (_, shown) = case.split_once('«').expect("an example marks its use");
        let (shown, _) = shown.split_once('»').expect("an example marks its use");
        let left = unread(&case.replace(['«', '»'], ""), true)
            .remove(&construct.to_string())
            .unwrap_or_else(|| panic!("the example of `{construct}` leaves none unread"));
        let left: Vec<&str> = left.into_iter().collect();
        let shown = shown.replace('|', "\\|");
        // A code span that holds a backtick needs two around it.
        let shown = match shown.contains('`') {
            true => format!("`` {shown} ``"),
            false => format!("`{shown}`"),
        };
        writeln!(
            out,
            "| {construct} | {clauses} | {shown} | {} |",
            left.join(", ")
        )
        .unwrap();
    }

    let calls = source(&root.join("src/elab/call.rs"));
    let mut distributions = system_names(&calls, "is_distribution");
    let mut evaluated = system_names(&calls, "system");
    evaluated.append(&mut system_names(&calls, "computed"));
    let mut typed = system_names(&calls, "system_type");
    let mut runtime = system_names(&calls, "system_reason");
    typed.extend(distributions.iter().cloned());
    runtime.append(&mut distributions);
    let known: BTreeSet<String> =
        (evaluated.iter().chain(&typed).chain(&runtime).cloned()).collect();
    let listed: Vec<&str> = (SYSTEM.iter())
        .flat_map(|(_, names)| names.iter().copied())
        .collect();
    same("the system functions", known, &listed);
    out.push_str(SYSTEM_FUNCTIONS);
    out.push_str("\n| Name | Clause | Type | Value |\n| --- | --- | --- | --- |\n");
    for (clause, names) in SYSTEM {
        for name in *names {
            let ty = match typed.contains(*name) {
                true => "known",
                false => "not modelled",
            };
            let value = match (evaluated.contains(*name), runtime.contains(*name)) {
                (true, _) => "evaluated",
                (_, true) => "when run",
                _ => "not modelled",
            };
            writeln!(out, "| `{name}` | {clause} | {ty} | {value} |").unwrap();
        }
    }

    expect_file![root.join("../../docs/constructs.md")].assert_eq(&out);
}

/// Every case of the crate's and the parser's has a row for what it leaves
/// unread.
#[test]
fn cases_leave_only_listed_constructs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for dir in ["tests/data", "../astli-parse/tests/data"] {
        let cases = snapshots::cases(&root.join(dir), &[]).cases;
        cases.par_iter().for_each(|case| {
            for construct in unread(&case.text(), false).into_keys() {
                assert!(listed(&construct), "{}", missing(&construct, &case.name));
            }
        });
    }
}

/// Fails if `hir`, lowered from `place`, holds a region of a construct with
/// no row.
pub fn regions_are_listed(hir: &Hir, place: &str) {
    for (_, region) in hir.opaques() {
        // OpenTitan's `` csr.`gfn `` is `csr.$sformatf("%m")` where UVM is
        // not defined, which is no SystemVerilog.
        let invalid = region.construct == Construct::Syntax(FIELD_EXPR);
        if region.holds != Holds::Unparsed && !invalid {
            let construct = region.construct.to_string();
            assert!(listed(&construct), "{}", missing(&construct, place));
        }
    }
}

fn listed(name: &str) -> bool {
    (UNMODELLED.iter()).any(|(construct, ..)| construct.to_string() == name)
}

fn missing(construct: &str, place: &str) -> String {
    format!("{place}: `{construct}` is not modelled and has no row in `UNMODELLED`")
}

/// The constructs `text` leaves unread, by name, and what each leaves
/// unknown: every definition built at its defaults, and each expression and
/// symbol of it asked. A case with an error leaves none, as that may be why;
/// an `example` may have one on purpose. Only an example's expressions are
/// evaluated, which takes seconds in a case that spends the budget at each.
fn unread(text: &str, example: bool) -> BTreeMap<String, BTreeSet<&'static str>> {
    let mut found: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    let mut session = Session::new();
    let file = session.add("case.sv", text.to_string());
    let expanded = session.expand(file);
    let parsed = parse_expanded(&session, &expanded.tokens);
    if !example && !(expanded.diagnostics.is_empty() && parsed.diagnostics.is_empty()) {
        return found;
    }
    let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
    let (file, hir) = elaboration.design().files().next().unwrap();
    for (_, region) in hir.opaques() {
        let name = region.construct.to_string();
        found.entry(name).or_default().insert("region");
    }
    let mut note = |reason: Option<Reason>, what| {
        if let Some(Reason::Unmodelled(construct)) = reason {
            found.entry(construct.to_string()).or_default().insert(what);
        }
    };
    for (definition, declared) in hir.symbols() {
        let at = |symbol| SymbolRef { file, symbol };
        let SymbolKind::Definition { scope, .. } = declared.kind else {
            continue;
        };
        let Some(body) = elaboration.body(at(definition)) else {
            continue;
        };
        for (symbol, _) in hir.symbols() {
            note(elaboration.symbol_type(body, at(symbol)).reason(), "type");
        }
        for member in &hir[scope].members {
            if let Member::Declare(symbol) = member {
                note(elaboration.value(body, *symbol).reason(), "value");
            }
        }
        let built = Built::new(&elaboration, &[body]);
        let reasons = TypedBody::each(&elaboration, &built, |typed, walked| {
            (typed.exprs())
                .map(|(id, expr)| {
                    let value = (example.then(|| typed.value(walked, id)).flatten())
                        .and_then(|value| value.reason());
                    (expr.own.reason(), value)
                })
                .collect::<Vec<_>>()
        });
        for (ty, value) in reasons.into_iter().flatten() {
            note(ty, "type");
            note(value, "value");
        }
    }
    found
}

fn source(path: &PathBuf) -> syn::File {
    let text = std::fs::read_to_string(path).expect("a source file of the crate");
    syn::parse_file(&text).expect("the crate compiles")
}

/// The variants of the enum `name` of `file`.
fn variants(file: &syn::File, name: &str) -> BTreeSet<String> {
    let found = file.items.iter().find_map(|item| match item {
        syn::Item::Enum(it) if it.ident == name => Some(it),
        _ => None,
    });
    let found = found.unwrap_or_else(|| panic!("no enum `{name}`"));
    (found.variants.iter())
        .map(|variant| variant.ident.to_string())
        .collect()
}

/// The names of system functions the function `name` of `file` spells.
fn system_names(file: &syn::File, name: &str) -> BTreeSet<String> {
    let block = file.items.iter().find_map(|item| match item {
        syn::Item::Fn(it) if it.sig.ident == name => Some(it.block.to_token_stream()),
        syn::Item::Impl(it) => it.items.iter().find_map(|item| match item {
            syn::ImplItem::Fn(it) if it.sig.ident == name => Some(it.block.to_token_stream()),
            _ => None,
        }),
        _ => None,
    });
    let mut found = BTreeSet::new();
    let block = block.unwrap_or_else(|| panic!("no function `{name}`"));
    spelled(block, &mut found);
    found
}

fn spelled(tokens: TokenStream, found: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => spelled(group.stream(), found),
            TokenTree::Literal(literal) => {
                let text = literal.to_string();
                let text = text.trim_matches('"');
                if text.starts_with('$') {
                    found.insert(text.to_string());
                }
            }
            _ => {}
        }
    }
}

/// Fails unless `listed` is what the source holds, each once.
fn same(what: &str, source: BTreeSet<String>, listed: &[&str]) {
    unique(what, listed.iter().map(|name| name.to_string()));
    let listed: BTreeSet<String> = listed.iter().map(|name| name.to_string()).collect();
    let added: Vec<_> = source.difference(&listed).collect();
    let gone: Vec<_> = listed.difference(&source).collect();
    assert!(
        added.is_empty() && gone.is_empty(),
        "{what}: no row for {added:?}, and a row but nothing in the source for {gone:?}"
    );
}

fn unique(what: &str, names: impl Iterator<Item = String>) {
    let mut seen = BTreeSet::new();
    for name in names {
        assert!(!seen.contains(&name), "{what}: two rows for `{name}`");
        seen.insert(name);
    }
}

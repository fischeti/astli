//! The rule table, and what a rule reports through.

use std::fmt;
use std::ops::Range;

use astli_parse::SyntaxTree;
use astli_sema::{Access, Design, Elaboration, FileId, Hir, Names, SymbolRef};
use astli_syntax::ast::AstNode;
use astli_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, significant_range};
use astli_text::{Code, Diagnostic, Origins, Severity, Span};
use rowan::TextRange;

use crate::built::Findings;
use crate::hardware::Hardware;
use crate::nodes::Nodes;
use crate::options::{OptionKind, Options, RuleOption};
use crate::rules::{
    begin, case, clocks, declarations, docs, drivers, expressions, files, forbidden, generate,
    instances, items, labels, names, portability, preproc, procedural, registers, resets, selects,
    shadows, signedness, tokens, types, unused, widths,
};
use crate::{Level, Linter};

/// Every rule, in the order `--list` prints them: by group, then by name.
pub static RULES: &[Rule] = &[
    Rule {
        name: "always-comb-blocking",
        group: Group::Correctness,
        summary: "a non-blocking assignment in `always_comb`",
        check: Check::Tree(procedural::always_comb_blocking),
        options: &[],
    },
    Rule {
        name: "always-ff-non-blocking",
        group: Group::Correctness,
        summary: "a blocking assignment in `always_ff` or an edge-triggered `always` to a variable not declared in it",
        check: Check::Tree(procedural::always_ff_non_blocking),
        options: &[],
    },
    Rule {
        name: "duplicate-case-item",
        group: Group::Correctness,
        summary: "a `case` label written twice, so its second item is never taken",
        check: Check::Tree(case::duplicate_case_item),
        options: &[],
    },
    Rule {
        name: "mixed-assignment",
        group: Group::Correctness,
        summary: "a variable written with `=` and with `<=` in one procedural block",
        check: Check::Tree(procedural::mixed_assignment),
        options: &[],
    },
    Rule {
        name: "always-comb",
        group: Group::Suspicious,
        summary: "`always @*` where `always_comb` would say what it is",
        check: Check::Tree(procedural::always_comb),
        options: &[],
    },
    Rule {
        name: "case-incomplete",
        group: Group::Suspicious,
        summary: "a `case` with no `default` whose items leave a member of its enum, or a value of its selector of at most 16 bits, unmatched, in what `--top` builds",
        check: Check::Built(case::case_incomplete),
        options: &[],
    },
    Rule {
        name: "case-overlap",
        group: Group::Suspicious,
        summary: "a `case` item every value of which the items before it match, or in a `unique` or `unique0` case, one value of which one before it does, in what `--top` builds",
        check: Check::Built(case::case_overlap),
        options: &[],
    },
    Rule {
        name: "constant-comparison",
        group: Group::Suspicious,
        summary: "a comparison whose operands' widths decide its result, or with the same operand on both sides, in what `--top` builds",
        check: Check::Built(widths::constant_comparison),
        options: &[],
    },
    Rule {
        name: "explicit-static",
        group: Group::Suspicious,
        summary: "a variable in a procedural block or a static routine given a value where it is declared, without `static`",
        check: Check::Tree(declarations::explicit_static),
        options: &[],
    },
    Rule {
        name: "forbid-defparam",
        group: Group::Suspicious,
        summary: "`defparam`, which overrides a parameter from elsewhere in the hierarchy",
        check: Check::Tree(tokens::forbid_defparam),
        options: &[],
    },
    Rule {
        name: "implicit-net",
        group: Group::Suspicious,
        summary: "a name nothing declares, connected to a port or assigned continuously, which declares a one-bit net",
        check: Check::Design(declarations::implicit_net),
        options: &[],
    },
    Rule {
        name: "incomplete-sensitivity",
        group: Group::Suspicious,
        summary: "an `always @(a or b)` whose list leaves out a signal the process reads, so that simulation differs from the hardware, in what `--top` builds",
        check: Check::Modules(procedural::incomplete_sensitivity),
        options: &[],
    },
    Rule {
        name: "inferred-latch",
        group: Group::Suspicious,
        summary: "a variable an `always_comb` or `always @*` assigns on some paths and not on another, where it keeps its value in a latch, in what `--top` builds",
        check: Check::Modules(procedural::inferred_latch),
        options: &[],
    },
    Rule {
        name: "mixed-signedness",
        group: Group::Suspicious,
        summary: "a binary operator, comparison or `?:` whose operands differ in signedness, so that it reads the signed one as unsigned, in what `--top` builds",
        check: Check::Built(signedness::mixed_signedness),
        options: &[CONVERSIONS],
    },
    Rule {
        name: "read-before-write",
        group: Group::Suspicious,
        summary: "a variable an `always_comb` reads before it assigns it, so that simulation reads an old value, in what `--top` builds",
        check: Check::Modules(procedural::read_before_write),
        options: &[],
    },
    Rule {
        name: "real-conversion",
        group: Group::Suspicious,
        summary: "a real rounded to an integral target, port or argument, in what `--top` builds",
        check: Check::Built(widths::real_conversion),
        options: &[],
    },
    Rule {
        name: "select-out-of-range",
        group: Group::Suspicious,
        summary: "a constant bit-select, part-select or index outside a vector's or an array's range, in what `--top` builds",
        check: Check::Built(selects::select_out_of_range),
        options: &[],
    },
    Rule {
        name: "shadowed-declaration",
        group: Group::Suspicious,
        summary: "a net, variable, parameter or genvar named as one a scope around it, or a wildcard import, declares",
        check: Check::Design(shadows::shadowed_declaration),
        options: &[FORMALS],
    },
    Rule {
        name: "shift-overflow",
        group: Group::Suspicious,
        summary: "a shift by a constant that moves out every bit its operand is computed at, in what `--top` builds",
        check: Check::Built(widths::shift_overflow),
        options: &[],
    },
    Rule {
        name: "unconnected-input",
        group: Group::Suspicious,
        summary: "an input or inout an instance leaves unconnected, without a default or `.port()`",
        check: Check::Design(instances::unconnected_input),
        options: &[],
    },
    Rule {
        name: "undriven-signal",
        group: Group::Suspicious,
        summary: "a signal of a module, interface or program read and never written, or an output never driven",
        check: Check::Design(drivers::undriven_signal),
        options: &[],
    },
    Rule {
        name: "unknown-system-name",
        group: Group::Suspicious,
        summary: "a system task or function the standard does not name, as a misspelt `$display`",
        check: Check::Tree(tokens::unknown_system_name),
        options: &[ALLOW],
    },
    Rule {
        name: "unused-genvar",
        group: Group::Suspicious,
        summary: "a `genvar` of a module, interface or program that no loop header uses",
        check: Check::Design(unused::unused_genvar),
        options: &[IGNORE],
    },
    Rule {
        name: "unused-import",
        group: Group::Suspicious,
        summary: "an import nothing in the file uses",
        check: Check::Design(unused::unused_import),
        options: &[],
    },
    Rule {
        name: "unused-parameter",
        group: Group::Suspicious,
        summary: "a parameter of a module, interface or program nothing reads",
        check: Check::Design(unused::unused_parameter),
        options: &[IGNORE],
    },
    Rule {
        name: "unused-signal",
        group: Group::Suspicious,
        summary: "a net, variable or input of a module, interface or program, or of a function or task but a class's, nothing reads",
        check: Check::Design(unused::unused_signal),
        options: &[IGNORE],
    },
    Rule {
        name: "unused-subroutine",
        group: Group::Suspicious,
        summary: "a function or task of a module, interface or program nothing calls",
        check: Check::Design(unused::unused_subroutine),
        options: &[IGNORE],
    },
    Rule {
        name: "unused-type",
        group: Group::Suspicious,
        summary: "a typedef of a module, interface or program, or the type it declares, that no name uses",
        check: Check::Design(unused::unused_type),
        options: &[IGNORE],
    },
    Rule {
        name: "unused-waiver",
        group: Group::Suspicious,
        summary: "a name in an `astli_allow` that waived no finding of the rules that ran, reported by `astli lint` alone",
        check: Check::Waivers,
        options: &[],
    },
    Rule {
        name: "variable-initializer",
        group: Group::Suspicious,
        summary: "a variable in a module or interface, not a `const`, given a value where it is declared",
        check: Check::Tree(declarations::variable_initializer),
        options: &[],
    },
    Rule {
        name: "width-expand",
        group: Group::Suspicious,
        summary: "a value extended to a wider target, port or operand, in what `--top` builds",
        check: Check::Built(widths::width_expand),
        options: &[],
    },
    Rule {
        name: "width-trunc",
        group: Group::Suspicious,
        summary: "a value truncated to a narrower target or port, in what `--top` builds",
        check: Check::Built(widths::width_trunc),
        options: &[],
    },
    Rule {
        name: "always-ff",
        group: Group::Lowrisc,
        summary: "an edge-triggered `always` where `always_ff` would say what it is",
        check: Check::Tree(procedural::always_ff),
        options: &[],
    },
    Rule {
        name: "case-missing-default",
        group: Group::Lowrisc,
        summary: "a `case` with no `default` item that is not `unique` or `unique0`",
        check: Check::Tree(case::case_missing_default),
        options: &[],
    },
    Rule {
        name: "constraint-name-style",
        group: Group::Lowrisc,
        summary: "a constraint not `lower_snake_case` ending in `_c`",
        check: Check::Tree(names::constraint_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*_c"])],
    },
    Rule {
        name: "disable-statement",
        group: Group::Lowrisc,
        summary: "`disable` of a label that is no `begin` block around it, or is a process's whole body",
        check: Check::Tree(procedural::disable_statement),
        options: &[],
    },
    Rule {
        name: "enum-name-style",
        group: Group::Lowrisc,
        summary: "an enum type not `lower_snake_case` ending in `_e` or `_t`",
        check: Check::Tree(names::enum_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*_e", "*_t"])],
    },
    Rule {
        name: "explicit-function-lifetime",
        group: Group::Lowrisc,
        summary: "a function outside a class without `automatic` or `static`",
        check: Check::Tree(files::explicit_function_lifetime),
        options: &[],
    },
    Rule {
        name: "explicit-function-task-parameter-type",
        group: Group::Lowrisc,
        summary: "a function or task argument without a type",
        check: Check::Tree(types::explicit_function_task_parameter_type),
        options: &[],
    },
    Rule {
        name: "explicit-parameter-storage-type",
        group: Group::Lowrisc,
        summary: "a parameter without a type, other than one with a string value",
        check: Check::Tree(types::explicit_parameter_storage_type),
        options: &[],
    },
    Rule {
        name: "explicit-task-lifetime",
        group: Group::Lowrisc,
        summary: "a task outside a class without `automatic` or `static`",
        check: Check::Tree(files::explicit_task_lifetime),
        options: &[],
    },
    Rule {
        name: "forbid-reg",
        group: Group::Lowrisc,
        summary: "`reg`, where `logic` says the same",
        check: Check::Tree(tokens::forbid_reg),
        options: &[],
    },
    Rule {
        name: "forbid-wildcard-connection",
        group: Group::Lowrisc,
        summary: "an instance connecting its ports with `.*`",
        check: Check::Tree(instances::forbid_wildcard_connection),
        options: &[],
    },
    Rule {
        name: "generate-label",
        group: Group::Lowrisc,
        summary: "a generate block without a label",
        check: Check::Tree(generate::generate_label),
        options: &[],
    },
    Rule {
        name: "generate-label-prefix",
        group: Group::Lowrisc,
        summary: "a generate block label not starting with `gen_` or `g_`",
        check: Check::Tree(generate::generate_label_prefix),
        options: &[patterns(&["gen_*", "g_*"])],
    },
    Rule {
        name: "instance-name-style",
        group: Group::Lowrisc,
        summary: "an instance not `lower_snake_case`",
        check: Check::Tree(names::instance_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*"])],
    },
    Rule {
        name: "interface-filename",
        group: Group::Lowrisc,
        summary: "a file declaring interfaces, none named as the file is",
        check: Check::Tree(files::interface_filename),
        options: &[],
    },
    Rule {
        name: "interface-name-style",
        group: Group::Lowrisc,
        summary: "an interface not `lower_snake_case` ending in `_if`",
        check: Check::Tree(names::interface_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*_if"])],
    },
    Rule {
        name: "macro-name-style",
        group: Group::Lowrisc,
        summary: "a macro not `ALL_CAPS`, other than UVM's `uvm_` ones",
        check: Check::Tree(names::macro_name_style),
        options: &[cases(&["ALL_CAPS"]), patterns(&["*"])],
    },
    Rule {
        name: "module-begin-block",
        group: Group::Lowrisc,
        summary: "a `begin` block directly in a module",
        check: Check::Tree(generate::module_begin_block),
        options: &[],
    },
    Rule {
        name: "module-filename",
        group: Group::Lowrisc,
        summary: "a file declaring modules, none named as the file is",
        check: Check::Tree(files::module_filename),
        options: &[],
    },
    Rule {
        name: "module-name-style",
        group: Group::Lowrisc,
        summary: "a module not `lower_snake_case`",
        check: Check::Tree(names::module_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*"])],
    },
    Rule {
        name: "module-parameter",
        group: Group::Lowrisc,
        summary: "an instance setting more than one parameter, some by position",
        check: Check::Tree(instances::module_parameter),
        options: &[],
    },
    Rule {
        name: "module-port",
        group: Group::Lowrisc,
        summary: "an instance connecting more than one port, some by position",
        check: Check::Tree(instances::module_port),
        options: &[],
    },
    Rule {
        name: "package-filename",
        group: Group::Lowrisc,
        summary: "a package not named as its file is",
        check: Check::Tree(files::package_filename),
        options: &[],
    },
    Rule {
        name: "package-name-style",
        group: Group::Lowrisc,
        summary: "a package not `lower_snake_case` ending in `_pkg`",
        check: Check::Tree(names::package_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*_pkg"])],
    },
    Rule {
        name: "packed-dimensions-range-ordering",
        group: Group::Lowrisc,
        summary: "a packed range in ascending order, `[0:7]`",
        check: Check::Tree(types::packed_dimensions_range_ordering),
        options: &[],
    },
    Rule {
        name: "parameter-name-style",
        group: Group::Lowrisc,
        summary: "a parameter neither `CamelCase` nor `ALL_CAPS`",
        check: Check::Tree(names::parameter_name_style),
        options: &[cases(&["CamelCase", "ALL_CAPS"]), patterns(&["*"])],
    },
    Rule {
        name: "port-name-suffix",
        group: Group::Lowrisc,
        summary: "a module's port not ending in `_i`, `_o` or `_io` as its direction says",
        check: Check::Tree(names::port_name_suffix),
        options: &[
            directed("input", &["*_i", "*_ni", "*_pi"]),
            directed("output", &["*_o", "*_no", "*_po"]),
            directed("inout", &["*_io", "*_nio", "*_pio"]),
        ],
    },
    Rule {
        name: "positive-meaning-parameter-name",
        group: Group::Lowrisc,
        summary: "a parameter named `Disable...`",
        check: Check::Tree(names::positive_meaning_parameter_name),
        options: &[],
    },
    Rule {
        name: "signal-name-style",
        group: Group::Lowrisc,
        summary: "a net, variable or port of a design element not `lower_snake_case`",
        check: Check::Tree(names::signal_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*"])],
    },
    Rule {
        name: "struct-union-name-style",
        group: Group::Lowrisc,
        summary: "a struct or union type not `lower_snake_case` ending in `_t`",
        check: Check::Tree(names::struct_union_name_style),
        options: &[cases(&["lower_snake_case"]), patterns(&["*_t"])],
    },
    Rule {
        name: "typedef-enums",
        group: Group::Lowrisc,
        summary: "an `enum` without a `typedef`",
        check: Check::Tree(types::typedef_enums),
        options: &[],
    },
    Rule {
        name: "unpacked-dimensions-range-ordering",
        group: Group::Lowrisc,
        summary: "an unpacked range in descending order, `[7:0]`",
        check: Check::Tree(types::unpacked_dimensions_range_ordering),
        options: &[],
    },
    Rule {
        name: "v2001-generate-begin",
        group: Group::Lowrisc,
        summary: "a `begin` block directly inside `generate`",
        check: Check::Tree(generate::v2001_generate_begin),
        options: &[],
    },
    Rule {
        name: "always-ff-registers-only",
        group: Group::Restriction,
        summary: "logic in `always_ff` beyond what a flop takes, a reset, a clear and an enable: an operator, a function call, a `case`, a condition of more than one signal or past the enable, a second clear, a mux, or a register loaded twice",
        check: Check::Design(registers::always_ff_registers_only),
        options: &[],
    },
    Rule {
        name: "clock-crossing",
        group: Group::Restriction,
        summary: "a register whose data one on another clock takes without two flops in a row, or that resets one there without a synchronizer",
        check: Check::Clocks(clocks::clock_crossing),
        options: &[CROSSING_SAFE],
    },
    Rule {
        name: "comparison-parentheses",
        group: Group::Restriction,
        summary: "a comparison inside `&&` or `||` without parentheses, as `a == b && c`",
        check: Check::Tree(expressions::comparison_parentheses),
        options: &[],
    },
    Rule {
        name: "conditional-macro",
        group: Group::Restriction,
        summary: "an `` `ifdef ``, `` `ifndef `` or `` `elsif `` on a macro the project does not allow and the file does not define",
        check: Check::Tree(preproc::conditional_macro),
        options: &[CONDITIONALS],
    },
    Rule {
        name: "endif-comment",
        group: Group::Restriction,
        summary: "an `` `endif `` without a comment naming the `` `ifdef ``'s macro",
        check: Check::Tree(preproc::endif_comment),
        options: &[],
    },
    Rule {
        name: "end-label",
        group: Group::Restriction,
        summary: "a closing keyword, as `endmodule` or `endfunction`, without the label naming what it closes",
        check: Check::Tree(labels::end_label),
        options: &[],
    },
    Rule {
        name: "explicit-begin",
        group: Group::Restriction,
        summary: "an `if`, `else`, loop or procedural block whose body has no `begin`",
        check: Check::Tree(begin::explicit_begin),
        options: &[],
    },
    Rule {
        name: "file-without-design-element",
        group: Group::Restriction,
        summary: "a `.sv` or `.v` file that declares no module, interface, program, package, primitive, config or checker",
        check: Check::Tree(files::file_without_design_element),
        options: &[],
    },
    Rule {
        name: "forbid-assertion",
        group: Group::Restriction,
        summary: "an `assert`, `assume`, `cover`, `restrict` or `expect` statement, immediate or concurrent, written outside a macro",
        check: Check::Tree(forbidden::forbid_assertion),
        options: &[],
    },
    Rule {
        name: "forbid-attribute",
        group: Group::Restriction,
        summary: "an attribute whose name `names` lists and `allow` does not, other than `astli_allow`",
        check: Check::Tree(forbidden::forbid_attribute),
        options: &[FORBIDDEN_NAMES, FORBIDDEN_ALLOW],
    },
    Rule {
        name: "forbid-derived-clock",
        group: Group::Restriction,
        summary: "a clock that a gate, a mux or a register makes from another",
        check: Check::Clocks(clocks::forbid_derived_clock),
        options: &[],
    },
    Rule {
        name: "forbid-macro",
        group: Group::Restriction,
        summary: "a use of a macro whose name `names` lists and `allow` does not",
        check: Check::Tree(forbidden::forbid_macro),
        options: &[FORBIDDEN_NAMES, FORBIDDEN_ALLOW],
    },
    Rule {
        name: "forbid-negative-array-dim",
        group: Group::Restriction,
        summary: "a negative literal bound in a dimension",
        check: Check::Tree(items::forbid_negative_array_dim),
        options: &[],
    },
    Rule {
        name: "invalid-system-task-function",
        group: Group::Restriction,
        summary: "`$random`, `$dist_*`, `$psprintf` or `$srandom`",
        check: Check::Tree(tokens::invalid_system_task_function),
        options: &[],
    },
    Rule {
        name: "legacy-generate-region",
        group: Group::Restriction,
        summary: "a `generate` ... `endgenerate` region",
        check: Check::Tree(items::legacy_generate_region),
        options: &[],
    },
    Rule {
        name: "legacy-genvar-declaration",
        group: Group::Restriction,
        summary: "a `genvar` declared apart from its loop",
        check: Check::Tree(items::legacy_genvar_declaration),
        options: &[],
    },
    Rule {
        name: "missing-doc-comment",
        group: Group::Restriction,
        summary: "a module, or a parameter of one that an instance can set, without a doc comment above it or after it on its line",
        check: Check::Tree(docs::missing_doc_comment),
        options: &[DOC_ITEMS, DOC_MARKER],
    },
    Rule {
        name: "mixed-operator-parentheses",
        group: Group::Restriction,
        summary: "`&&` inside `||`, a bitwise operator or a comparison inside a looser bitwise one, or `+` or `-` inside a shift, without parentheses, as `a || b && c`",
        check: Check::Tree(expressions::mixed_operator_parentheses),
        options: &[],
    },
    Rule {
        name: "one-bit-comparison",
        group: Group::Restriction,
        summary: "`==` or `!=` with a one-bit literal, as `a == 1'b1`, where the signal alone or its `!` would do",
        check: Check::Tree(expressions::one_bit_comparison),
        options: &[],
    },
    Rule {
        name: "one-module-per-file",
        group: Group::Restriction,
        summary: "a second module in one file",
        check: Check::Tree(items::one_module_per_file),
        options: &[],
    },
    Rule {
        name: "proper-parameter-declaration",
        group: Group::Restriction,
        summary: "a `parameter` outside a parameter list but in the body of a test without one, or a `localparam` outside a design element, class or package",
        check: Check::Tree(items::proper_parameter_declaration),
        options: &[],
    },
    Rule {
        name: "reset-in-logic",
        group: Group::Restriction,
        summary: "an asynchronous reset gated, driven by logic, read as data, or enabling a register it does not reset",
        check: Check::Clocks(resets::reset_in_logic),
        options: &[],
    },
    Rule {
        name: "reset-kind",
        group: Group::Restriction,
        summary: "a register that resets asynchronously where `kind` is `sync`, or at its clock's edge where it is `async`",
        check: Check::Clocks(resets::reset_kind),
        options: &[RESET_KIND],
    },
    Rule {
        name: "uvm-macro-semicolon",
        group: Group::Restriction,
        summary: "a `;` after a `` `uvm_ `` macro call",
        check: Check::Tree(preproc::uvm_macro_semicolon),
        options: &[],
    },
    Rule {
        name: "assignment-pattern-cast",
        group: Group::Portability,
        summary: "a cast of an untyped assignment pattern, `s_t'('{...})`, which Verilator 5.054 rejects; `s_t'{...}` means the same",
        check: Check::Tree(portability::assignment_pattern_cast),
        options: &[],
    },
    Rule {
        name: "assignment-pattern-key",
        group: Group::Portability,
        summary: "a scoped name or a cast as an assignment pattern's key, `'{p::A: 1}`, reported rejected by Synopsys VCS or RTL Architect",
        check: Check::Tree(portability::assignment_pattern_key),
        options: &[],
    },
    Rule {
        name: "assignment-pattern-port",
        group: Group::Portability,
        summary: "an untyped assignment pattern connected to a port, `.p('{...})`, reported rejected by Synopsys VCS or RTL Architect",
        check: Check::Tree(portability::assignment_pattern_port),
        options: &[],
    },
    Rule {
        name: "bit-counting-function",
        group: Group::Portability,
        summary: "`$onehot`, `$onehot0` or `$countones` of a signal in hardware that a top with `synthesis = true` builds, reported rejected by Synopsys VCS or RTL Architect",
        check: Check::Synthesized(portability::bit_counting_function),
        options: &[],
    },
    Rule {
        name: "parenthesized-member-select",
        group: Group::Portability,
        summary: "a member selected from a parenthesized expression, `(s).f`, reported rejected by Synopsys VCS or RTL Architect, and rejected by Verible",
        check: Check::Tree(portability::parenthesized_member_select),
        options: &[],
    },
    Rule {
        name: "type-operator",
        group: Group::Portability,
        summary: "`type(...)` outside a type parameter's value, as `var type(a) b;`, reported rejected by Synopsys VCS or RTL Architect",
        check: Check::Tree(portability::type_operator),
        options: &[],
    },
];

/// One lint rule.
pub struct Rule {
    /// The name diagnostics carry as their code, and configuration uses.
    pub name: &'static str,
    pub group: Group,
    /// What the rule finds, in a phrase.
    pub summary: &'static str,
    pub(crate) check: Check,
    /// What a project may set of it beyond its level.
    pub options: &'static [RuleOption],
}

/// The cases a naming rule's `*` may be in.
const fn cases(default: &'static [&'static str]) -> RuleOption {
    RuleOption {
        key: "case",
        kind: OptionKind::Cases,
        default,
        summary: "the cases a name may be in",
    }
}

/// Whether `mixed-signedness` also reports an unsigned value given to a
/// signed target as wide as it, which RTL does on purpose to read a value's
/// bits as a signed number.
const CONVERSIONS: RuleOption = RuleOption {
    key: "conversions",
    kind: OptionKind::Flag,
    default: &["false"],
    summary: "whether an unsigned value given to a signed target as wide as it is reported too",
};

/// The names an unused rule never reports. lowRISC marks one so, as
/// `unused_spare`; in any case, since `Unused` and `UNUSED_` mean the same.
const IGNORE: RuleOption = RuleOption {
    key: "ignore",
    kind: OptionKind::Ignored,
    default: &["*unused*"],
    summary: "the names it never reports, each spelled out or with a `*` for the rest, matched ignoring case",
};

/// Whether a subroutine's formals count among what is reported.
const FORMALS: RuleOption = RuleOption {
    key: "formals",
    kind: OptionKind::Flag,
    default: &["false"],
    summary: "whether it also reports a formal of a function or task, which names a signal around it",
};

/// The system names a project adds to what the standard has: a simulator's,
/// a waveform dumper's or a PLI library's. The default holds the dumpers',
/// and the transaction recording UVM calls on Questa.
const ALLOW: RuleOption = RuleOption {
    key: "allow",
    kind: OptionKind::Names,
    default: &[
        "$fsdb*",
        "$vcdplus*",
        "$wlf*",
        "$shm_*",
        "$*_transaction",
        "$add_attribute",
    ],
    summary: "the names, each spelled out or with a `*` for the rest, that it never reports",
};

/// The macros a project builds with and without, each one more
/// configuration to compile and test. None by default, since which are
/// worth that is the project's to say.
const CONDITIONALS: RuleOption = RuleOption {
    key: "allow",
    kind: OptionKind::Names,
    default: &[],
    summary: "the macros, each spelled out or with a `*` for the rest, that it never reports",
};

/// The attributes or macros a project forbids. None by default: which
/// are unwanted is the project's to say.
const FORBIDDEN_NAMES: RuleOption = RuleOption {
    key: "names",
    kind: OptionKind::Names,
    default: &[],
    summary: "the names, each spelled out or with a `*` for the rest, that it reports",
};

/// The names a forbidding rule never reports though `names` matches them: a
/// project's own among another library's, which a pattern can only include.
const FORBIDDEN_ALLOW: RuleOption = RuleOption {
    key: "allow",
    kind: OptionKind::Names,
    default: &[],
    summary: "the names, each spelled out or with a `*` for the rest, that it never reports, though `names` matches them",
};

/// What `clock-crossing` trusts. A handshake or a FIFO is right by how its
/// parts work together, which no path between two registers shows.
const CROSSING_SAFE: RuleOption = RuleOption {
    key: "safe",
    kind: OptionKind::Names,
    default: &[],
    summary: "the modules, or signals of a module, as `otp_ctrl.fuses_o`, each spelled out or with a `*` for the rest, whose crossings are safe",
};

/// What `missing-doc-comment` asks a doc comment of: a module, and each
/// parameter of one an instance can set.
const DOC_ITEMS: RuleOption = RuleOption {
    key: "items",
    kind: OptionKind::Choices(&["module", "parameter"]),
    default: &["module", "parameter"],
    summary: "what needs a doc comment, of `module` and `parameter`",
};

/// What a line comment starts with to be a doc comment: `///`, as Rust's
/// are and as documentation generators for SystemVerilog read them.
const DOC_MARKER: RuleOption = RuleOption {
    key: "marker",
    kind: OptionKind::Marker,
    default: &["///"],
    summary: "what a line comment starts with to be a doc comment",
};

/// How a project's registers reset. Neither is the better one, so the rule
/// waits for the project to say.
const RESET_KIND: RuleOption = RuleOption {
    key: "kind",
    kind: OptionKind::Choice(&["async", "all-async", "sync"]),
    default: &[],
    summary: "how a register is to reset, `\"async\"`, `\"sync\"`, or `\"all-async\"`, where one without a reset is reported too; nothing is until it is set",
};

/// The patterns a naming rule holds a name to.
const fn patterns(default: &'static [&'static str]) -> RuleOption {
    RuleOption {
        key: "patterns",
        kind: OptionKind::Patterns,
        default,
        summary: "the names a name may be, each spelled out or with a `*` for the rest",
    }
}

/// The patterns a port of one direction is named by.
const fn directed(key: &'static str, default: &'static [&'static str]) -> RuleOption {
    RuleOption {
        key,
        kind: OptionKind::Patterns,
        default,
        summary: "the names a port of that direction may have, each spelled out or with a `*` for the rest",
    }
}

impl Rule {
    /// What the rule reads.
    pub fn layer(&self) -> Layer {
        match self.check {
            Check::Tree(_) | Check::Waivers => Layer::Tree,
            Check::Design(_) => Layer::Design,
            Check::Built(_) | Check::Modules(_) | Check::Synthesized(_) | Check::Clocks(_) => {
                Layer::Built
            }
        }
    }
}

/// What a rule reads, each layer made from the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// One file's tree, as written.
    Tree,
    /// A file of a design, expanded and lowered, its names resolved and
    /// each definition at its parameters' defaults.
    Design,
    /// What the tops build, and so read only given them.
    Built,
}

/// A rule's check, of what its layer gives it.
pub(crate) enum Check {
    Tree(fn(&mut Cx)),
    Design(fn(&mut DesignCx)),
    /// Of what the tops build.
    Built(fn(&mut DesignCx)),
    /// Of the hardware each module of what the tops build describes, which
    /// costs more to make than the rest together, so no other rule waits for
    /// it.
    Modules(fn(&mut DesignCx)),
    /// Of that hardware below the tops that are synthesized alone, and so not
    /// run without one.
    Synthesized(fn(&mut DesignCx)),
    /// Of the clocks and resets followed through all of that hardware.
    Clocks(fn(&mut DesignCx)),
    /// A rule over what the others made of a file's waivers, which neither
    /// pass runs: [`Waivers::unused`] reports it once both have.
    ///
    /// [`Waivers::unused`]: crate::Waivers::unused
    Waivers,
}

impl fmt::Debug for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// What kind of problem a rule finds, which decides its default level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Almost certainly a bug. Denied by default.
    Correctness,
    /// Legal, and more often wrong than meant. Warned by default.
    Suspicious,
    /// lowRISC's Verilog style guide, as OpenTitan configures it. Warned by
    /// default.
    Lowrisc,
    /// A construct a project may choose to forbid. Allowed by default.
    Restriction,
    /// Legal SystemVerilog that some front end rejects, each rule naming
    /// the tool and the version that does. Allowed by default.
    Portability,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Correctness,
        Group::Suspicious,
        Group::Lowrisc,
        Group::Restriction,
        Group::Portability,
    ];

    /// The group called `name`, as configuration spells it.
    pub fn named(name: &str) -> Option<Group> {
        Group::ALL.into_iter().find(|group| group.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Group::Correctness => "correctness",
            Group::Suspicious => "suspicious",
            Group::Lowrisc => "lowrisc",
            Group::Restriction => "restriction",
            Group::Portability => "portability",
        }
    }

    /// The level of each of its rules when nothing is configured.
    pub fn level(self) -> Level {
        match self {
            Group::Correctness => Level::Deny,
            Group::Suspicious | Group::Lowrisc => Level::Warn,
            Group::Restriction | Group::Portability => Level::Allow,
        }
    }
}

/// What one rule reads and reports into, over one file's tree.
pub(crate) struct Cx<'a> {
    pub tree: &'a SyntaxTree,
    /// The tree's nodes, gathered once for every rule.
    pub nodes: &'a Nodes,
    /// The rule, and the values of its options.
    pub options: Options<'a>,
    pub severity: Severity,
    pub found: &'a mut Vec<Diagnostic>,
}

/// What one rule reads and reports into, over one file of a design and
/// what the tops build of it.
pub(crate) struct DesignCx<'a, 'd> {
    pub linter: &'a Linter<'d>,
    pub file: FileId,
    pub origins: &'a Origins,
    pub names: &'a Names,
    pub accesses: &'a [Access],
    /// The design, each definition at its parameters' defaults.
    pub elaboration: &'d Elaboration,
    /// What the built rules read of the file, in what the tops build;
    /// nothing without them.
    pub built: &'a Findings,
    /// What the hardware rules read of the file, as `built` is.
    pub hardware: &'a Hardware,
    /// The rule, and the values of its options.
    pub options: Options<'a>,
    pub severity: Severity,
    pub found: &'a mut Vec<Diagnostic>,
}

impl<'a, 'd> DesignCx<'a, 'd> {
    pub fn design(&self) -> &'d Design {
        self.elaboration.design()
    }

    pub fn hir(&self) -> &'d Hir {
        &self.elaboration.design()[self.file]
    }

    /// Whether a macro wrote what is at `at`, which its user can change only
    /// in the macro.
    pub fn written_by_macro(&self, at: Span) -> bool {
        self.origins.placed_by(at.src_id).is_some()
    }

    /// A diagnostic from this rule at `at`, at the level it runs at, for
    /// the rule to add labels and notes to before it reports it.
    pub fn diagnostic(&self, at: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.severity, Code(self.options.rule.name), at, message)
    }

    pub fn report(&mut self, diagnostic: Diagnostic) {
        self.found.push(diagnostic);
    }

    /// The bits of its symbol a partial access reaches, at the defaults of
    /// the definition it stands in; `None` for one to all of it, or where
    /// sema cannot evaluate its select.
    pub fn reach(&self, access: &Access) -> Option<Range<u64>> {
        let (place, within) = (access.place?, access.within?);
        let body = self.elaboration.body(SymbolRef {
            file: self.file,
            symbol: within,
        })?;
        self.elaboration.reach(body, place)
    }
}

impl<'a> Cx<'a> {
    /// The file's nodes `N` views, in the order of the file.
    pub fn nodes<N: AstNode>(&self) -> impl Iterator<Item = N> + use<'a, N> {
        self.nodes.of::<N>()
    }

    /// The file's nodes of `kinds`, in the order of the file.
    pub fn kinds(&self, kinds: &[SyntaxKind]) -> impl Iterator<Item = SyntaxNode> + use<'a> {
        self.nodes.kinds(kinds)
    }

    /// The file's tokens of `kind`, in the order of the file: one of those
    /// [`Nodes`] gathers.
    pub fn tokens(&self, kind: SyntaxKind) -> impl Iterator<Item = SyntaxToken> + use<'a> {
        self.nodes.tokens(kind)
    }

    /// A diagnostic from this rule at `range`, at the level it runs at, for
    /// the rule to add labels and notes to before it reports it.
    pub fn diagnostic(&self, range: TextRange, message: impl Into<String>) -> Diagnostic {
        let at = self.tree.span(range);
        Diagnostic::new(self.severity, Code(self.options.rule.name), at, message)
    }

    /// `node`'s range from its first token to its last, without the
    /// whitespace and comments the tree puts ahead of it.
    pub fn range(node: &SyntaxNode) -> TextRange {
        significant_range(node).unwrap_or(node.text_range())
    }

    pub fn report(&mut self, diagnostic: Diagnostic) {
        self.found.push(diagnostic);
    }

    /// `range` in the file, as a fix's edit takes it.
    pub fn span(&self, range: TextRange) -> Span {
        self.tree.span(range)
    }

    /// What a fix deletes to delete the token at `range`: its line, line
    /// break and all, when nothing else is on it, or else the token with the
    /// blanks between it and what it stands beside, so that neither a blank
    /// line nor a doubled space is left.
    pub fn deletion(&self, range: TextRange) -> TextRange {
        let source = self.tree.source();
        let (start, end) = (usize::from(range.start()), usize::from(range.end()));
        let blank = |b: u8| b == b' ' || b == b'\t';
        let before = source[..start]
            .bytes()
            .rev()
            .take_while(|&b| blank(b))
            .count();
        let after = source[end..].bytes().take_while(|&b| blank(b)).count();
        let opens = start - before == 0 || source.as_bytes()[start - before - 1] == b'\n';
        let closes = match source.as_bytes().get(end + after) {
            None => true,
            Some(b'\n') => true,
            Some(b'\r') => source.as_bytes().get(end + after + 1) == Some(&b'\n'),
            Some(_) => false,
        };
        let line_break = match &source[end + after..] {
            rest if rest.starts_with("\r\n") => 2,
            rest if rest.starts_with('\n') => 1,
            _ => 0,
        };
        let (start, end) = match (opens, closes) {
            (true, true) => (start - before, end + after + line_break),
            (true, false) => (start, end + after),
            (false, _) => (start - before, end),
        };
        TextRange::new((start as u32).into(), (end as u32).into())
    }
}

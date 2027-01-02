//! What `check` reports: errors the standard defines, and only where sema
//! is sure of them.

use astli_syntax::SyntaxKind::{self, INTERFACE_KW, OUTPUT_KW};
use astli_text::{Code, Diagnostic, Span};

use crate::elab::Elaboration;
use crate::hir::Name;
use crate::types::{Packed, Shape, Ty};
use crate::unread::Named;

/// A name declared nowhere it could be.
pub const UNDECLARED_NAME: Code = Code("undeclared-name");

/// A name used above its declaration, where nothing declares it before.
pub const USED_BEFORE_DECLARATION: Code = Code("used-before-declaration");

/// An instance of a module, interface or program no file declares.
pub const UNKNOWN_DEFINITION: Code = Code("unknown-definition");

/// A package no file declares, imported or named before `::`.
pub const UNKNOWN_PACKAGE: Code = Code("unknown-package");

/// `pkg::name`, or an import of it, where the package lacks `name`.
pub const NOT_IN_PACKAGE: Code = Code("not-in-package");

/// `C::name`, `this.name` or `super.name`, where the class and every class
/// it extends are known and none declares `name`.
pub const NOT_IN_CLASS: Code = Code("not-in-class");

/// `s.name`, where `s` is a struct or union whose members sema knows and
/// none is `name`.
pub const NOT_IN_STRUCT: Code = Code("not-in-struct");

/// `bus.name`, through an interface instance, an interface port or a
/// virtual interface, where the interface declares no `name` and nothing
/// in it may.
pub const NOT_IN_INTERFACE: Code = Code("not-in-interface");
pub const NOT_IN_MODPORT: Code = Code("not-in-modport");

/// A name two wildcard imports of one scope provide different
/// declarations of.
pub const AMBIGUOUS_IMPORT: Code = Code("ambiguous-import");

/// A connection by name to a port the definition lacks.
pub const UNKNOWN_PORT: Code = Code("unknown-port");

/// An override by name of a parameter the definition lacks.
pub const UNKNOWN_PARAMETER: Code = Code("unknown-parameter");

/// More connections by position than the definition has ports.
pub const TOO_MANY_PORTS: Code = Code("too-many-ports");

/// More overrides by position than the definition has parameters.
pub const TOO_MANY_PARAMETERS: Code = Code("too-many-parameters");

/// More arguments by position than the subroutine called has formals; the
/// preprocessor's code for a macro's.
pub const TOO_MANY_ARGUMENTS: Code = Code("too-many-arguments");

/// A call giving no value to a formal without a default; the
/// preprocessor's code for a macro's.
pub const MISSING_ARGUMENT: Code = Code("missing-argument");

/// An argument by name the subroutine called has no formal for.
pub const UNKNOWN_ARGUMENT: Code = Code("unknown-argument");

/// An override of a local parameter, which cannot be overridden.
pub const LOCAL_PARAMETER: Code = Code("local-parameter");

/// A parameter without a default that an instance, or a top, is built
/// without a value for.
pub const UNSET_PARAMETER: Code = Code("unset-parameter");

/// A port connected twice, a parameter overridden twice, or an argument
/// given twice.
pub const CONNECTED_TWICE: Code = Code("connected-twice");

/// An interface or `ref` port an instance leaves unconnected.
pub const PORT_NOT_CONNECTED: Code = Code("port-not-connected");

/// An instance's connections or overrides given both by position and by
/// name, or a call's argument by position after one by name.
pub const MIXED_ARGUMENTS: Code = Code("mixed-arguments");

/// A name declared twice in one scope.
pub const DECLARED_TWICE: Code = Code("declared-twice");

/// An object of a class that is `virtual` or an interface class; or a class
/// that is neither, and declares or inherits what it gives no body.
pub const ABSTRACT_CLASS: Code = Code("abstract-class");

/// A method or a constraint declared `extern`, whose body stands nowhere.
pub const MISSING_BODY: Code = Code("missing-body");

/// A method of a name every class has one of, which none may replace.
pub const BUILT_IN_METHOD: Code = Code("built-in-method");

/// A `randc` variable in a constraint that only takes `rand` ones.
pub const INVALID_RANDC: Code = Code("invalid-randc");

/// `C::name`, where `C` has parameters, outside `C`.
pub const UNSPECIALIZED_CLASS: Code = Code("unspecialized-class");

/// A forward typedef of a type its scope does not declare.
pub const UNDEFINED_TYPE: Code = Code("undefined-type");

/// A net written by a procedure, which only a variable may be.
pub const PROCEDURAL_NET_ASSIGNMENT: Code = Code("procedural-net-assignment");

/// A write to what is declared an input, which only what it is connected to
/// drives.
pub const ASSIGNED_INPUT: Code = Code("assigned-input");

/// A write to an expression no write can reach: a literal, a call, an
/// operator, where a variable or a net must stand, or a select, a member or
/// a concatenation of them.
pub const NOT_ASSIGNABLE: Code = Code("not-assignable");

/// A write to a constant: a parameter, a local parameter, a `specparam`, an
/// enum member, a genvar outside its loop's header, a `const ref` argument,
/// or a `const` variable anywhere but its declaration.
pub const ASSIGNED_CONSTANT: Code = Code("assigned-constant");

/// A `return` with a value where the subroutine returns none, without one
/// where it returns one, or inside a `fork`.
pub const INVALID_RETURN: Code = Code("invalid-return");

/// A function that waits: a delay, an event control, a `wait`, or a `fork`
/// that joins.
pub const WAITS_IN_FUNCTION: Code = Code("waits-in-function");

/// A variable or a `uwire` two things drive, in what is built, where the
/// standard allows one.
pub const MULTIPLE_DRIVERS: Code = Code("multiple-drivers");

/// An enum member's value the enum cannot take: a sized literal of another
/// width than its base type, an `x` or `z` in a 2-state enum, none after one
/// with an `x` or `z`, or another member's.
pub const INVALID_ENUM_VALUE: Code = Code("invalid-enum-value");

/// A default value on a member of a packed struct, whose bits have none of
/// their own.
pub const PACKED_MEMBER_DEFAULT: Code = Code("packed-member-default");

/// A `specparam` used outside a specify block and the `specparam`s.
pub const SPECPARAM_OUTSIDE_SPECIFY: Code = Code("specparam-outside-specify");

/// An indexed part-select of no bits, or fewer.
pub const EMPTY_SELECT: Code = Code("empty-select");

/// A part-select or slice whose ends are not in the order of the range it
/// selects from.
pub const REVERSED_SELECT: Code = Code("reversed-select");

/// A constant index outside the range of an unpacked array of constants.
pub const INDEX_OUT_OF_RANGE: Code = Code("index-out-of-range");

/// A value given where its type does not convert to the type it is given
/// to: an assignment, a connection, an argument, a `return`.
pub const INCOMPATIBLE_TYPE: Code = Code("incompatible-type");

/// An operator given an operand of a type it does not take.
pub const INVALID_OPERAND: Code = Code("invalid-operand");

/// A hierarchical name, or a net, a variable or a port, where a constant is
/// needed: a parameter's value or override, a generate condition, a
/// generate `case`'s selector or labels, a generate loop's header, a
/// declaration's dimension.
pub const NOT_CONSTANT: Code = Code("not-constant");

/// An unsized literal, `1` or `'1`, among the operands of a packed
/// concatenation or replication, each of which must have a size; a
/// warning.
pub const UNSIZED_CONCAT: Code = Code("unsized-concat");

/// An instance in what the tops build below which the tree never ends: it
/// builds a body that holds it, or stands past the depth a walk goes to.
pub const ENDLESS_INSTANCE: Code = Code("endless-instance");

/// An elaboration-time `$fatal` or `$error` in what the tops build.
pub const ELABORATION_ERROR: Code = Code("elaboration-error");

/// An elaboration-time `$warning` in what the tops build.
pub const ELABORATION_WARNING: Code = Code("elaboration-warning");

/// What astli does not read, type or evaluate, where something needs it:
/// an error where the tops build it, a warning elsewhere.
pub const UNSUPPORTED_CONSTRUCT: Code = Code("unsupported-construct");

/// What astli stops evaluating at a limit that keeps it from running
/// without end, where something needs it: an error where the tops build
/// it, a warning elsewhere. Also the first generate block past those a
/// walk of what the tops build enters.
pub const EVALUATION_LIMIT: Code = Code("evaluation-limit");

/// The codes of what astli does not read, which the language server does
/// not report and `check --warn-unsupported` reports as warnings.
pub const UNSUPPORTED: [Code; 2] = [UNSUPPORTED_CONSTRUCT, EVALUATION_LIMIT];

pub(crate) fn undeclared_name(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(UNDECLARED_NAME, at, format!("`{name}` is not declared"))
        .pointing("declared nowhere in scope")
}

pub(crate) fn used_before_declaration(name: &str, at: Span, declared: Span) -> Diagnostic {
    Diagnostic::error(
        USED_BEFORE_DECLARATION,
        at,
        format!("`{name}` is used before its declaration"),
    )
    .label(declared, "declared here")
    .note("a name is declared only from where its declaration stands")
}

pub(crate) fn unknown_definition(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        UNKNOWN_DEFINITION,
        at,
        format!("no module, interface or program is called `{name}`"),
    )
    .note("every file the design needs must be on the command line or in the filelist")
    .help(format!(
        "if a library supplies it, declare its ports in a file with `extern module {name} (...);`, \
         which `check` reads and `files` leaves out"
    ))
}

pub(crate) fn unknown_package(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        UNKNOWN_PACKAGE,
        at,
        format!("no package is called `{name}`"),
    )
    .note("every file the design needs must be on the command line or in the filelist")
}

pub(crate) fn not_in_package(package: &str, name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        NOT_IN_PACKAGE,
        at,
        format!("package `{package}` declares no `{name}`"),
    )
    .note("a package's imports are not its own; only an `export` passes them on")
}

/// `class` is the class named before `::`, or `None` for `this` or `super`.
pub(crate) fn not_in_class(class: Option<&str>, name: &str, at: Span) -> Diagnostic {
    let class = match class {
        Some(class) => format!("class `{class}`"),
        None => "the class".to_string(),
    };
    Diagnostic::error(
        NOT_IN_CLASS,
        at,
        format!("{class} has no member `{name}`, declared or inherited"),
    )
}

/// `first` and `second` are the packages of the two imports, where the
/// imports spell them.
pub(crate) fn ambiguous_import(name: &str, at: Span, first: &Name, second: &Name) -> Diagnostic {
    Diagnostic::error(
        AMBIGUOUS_IMPORT,
        at,
        format!(
            "`{name}` is imported from both `{}` and `{}`",
            first.text, second.text
        ),
    )
    .label(first.span, format!("`{}::*` provides one", first.text))
    .label(
        second.span,
        format!("`{}::*` provides another", second.text),
    )
    .help(format!(
        "import the one meant by name, as `import {}::{name};`, or write `{}::{name}`",
        first.text, first.text
    ))
}

/// `ty` is the typedef naming the struct or union, if one does.
pub(crate) fn not_in_struct(union: bool, ty: Option<&str>, name: &str, at: Span) -> Diagnostic {
    let what = if union { "union" } else { "struct" };
    let ty = match ty {
        Some(ty) => format!("{what} `{ty}`"),
        None => format!("the {what}"),
    };
    Diagnostic::error(NOT_IN_STRUCT, at, format!("{ty} has no member `{name}`"))
}

pub(crate) fn not_in_interface(interface: &str, name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        NOT_IN_INTERFACE,
        at,
        format!("interface `{interface}` declares no `{name}`"),
    )
}

/// `name`, which `interface` declares, reached through a port its modport
/// `modport` restricts.
pub(crate) fn not_in_modport(interface: &str, modport: &str, name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        NOT_IN_MODPORT,
        at,
        format!("modport `{modport}` of `{interface}` lists no `{name}`"),
    )
    .note("a port of a modport reaches only the signals and subroutines the modport lists")
}

/// A write through a port to `name`, which its modport `modport` lists as
/// an input.
pub(crate) fn assigned_modport_input(modport: &str, name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        ASSIGNED_INPUT,
        at,
        format!("`{name}` is an input of modport `{modport}`, which nothing writes through it"),
    )
}

/// `what` is "port", "parameter" or "argument".
pub(crate) fn unknown_connection(what: &str, definition: &str, name: &str, at: Span) -> Diagnostic {
    let code = match what {
        "port" => UNKNOWN_PORT,
        "argument" => UNKNOWN_ARGUMENT,
        _ => UNKNOWN_PARAMETER,
    };
    Diagnostic::error(code, at, format!("`{definition}` has no {what} `{name}`"))
}

pub(crate) fn too_many(
    what: &str,
    definition: &str,
    given: usize,
    has: usize,
    at: Span,
) -> Diagnostic {
    let code = match what {
        "port" => TOO_MANY_PORTS,
        "argument" => TOO_MANY_ARGUMENTS,
        _ => TOO_MANY_PARAMETERS,
    };
    Diagnostic::error(
        code,
        at,
        format!("{given} {what}s given by position, and `{definition}` has {has}"),
    )
}

/// No label points at `formal`, which may be declared in another file.
pub(crate) fn missing_argument(subroutine: &str, formal: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        MISSING_ARGUMENT,
        at,
        format!("`{subroutine}` is called with no value for `{formal}`, which has no default"),
    )
}

pub(crate) fn unset_parameter(
    instance: &str,
    parameter: &str,
    at: Span,
    declared: Span,
) -> Diagnostic {
    Diagnostic::error(
        UNSET_PARAMETER,
        at,
        format!("`{instance}` gives no value to `{parameter}`, which has no default"),
    )
    .label(declared, "declared without a default")
}

pub(crate) fn endless_instance(
    instance: &str,
    definition: &str,
    repeats: bool,
    at: Span,
) -> Diagnostic {
    match repeats {
        true => Diagnostic::error(
            ENDLESS_INSTANCE,
            at,
            format!("`{instance}` builds `{definition}`, which it already stands inside, so the tree never ends"),
        )
        .pointing(format!("with the parameters of the `{definition}` above it")),
        false => Diagnostic::error(
            ENDLESS_INSTANCE,
            at,
            format!(
                "`{instance}` is built more than {} levels down, so the tree may never end",
                Elaboration::DEPTH
            ),
        )
        .pointing(format!("builds `{definition}`"))
        .note(format!(
            "nothing below is checked: a design that ends stays well within {} levels of \
             instances and generate blocks",
            Elaboration::DEPTH
        )),
    }
}

pub(crate) fn unset_top_parameter(top: &str, parameter: &str, declared: Span) -> Diagnostic {
    Diagnostic::error(
        UNSET_PARAMETER,
        declared,
        format!("top `{top}` is built with no value for `{parameter}`, which has no default"),
    )
    .pointing("declared without a default")
    .note("a top's parameter is set by its `[top.NAME]` table's `params`, or by `-G`")
}

pub(crate) fn local_parameter(definition: &str, name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        LOCAL_PARAMETER,
        at,
        format!("parameter `{name}` of `{definition}` is local, so cannot be overridden"),
    )
}

pub(crate) fn connected_twice(what: &str, name: &str, at: Span, first: Span) -> Diagnostic {
    Diagnostic::error(
        CONNECTED_TWICE,
        at,
        format!("{what} `{name}` is given twice"),
    )
    .label(first, "first here")
}

/// `interface` says whether the port is an interface port, or else a `ref`
/// one. No label points at the port, which may be declared in another file.
pub(crate) fn port_not_connected(
    interface: bool,
    definition: &str,
    port: &str,
    at: Span,
) -> Diagnostic {
    let (kind, note) = match interface {
        true => (
            "interface port",
            "an interface port must be connected to an interface instance",
        ),
        false => (
            "`ref` port",
            "a `ref` port refers to the variable connected to it, so must be given one",
        ),
    };
    Diagnostic::error(
        PORT_NOT_CONNECTED,
        at,
        format!("{kind} `{port}` of `{definition}` is not connected"),
    )
    .note(note)
}

/// `what` is "port", "parameter" or "argument"; `first` is where the
/// first argument of the other kind is written, and whether it is by name.
pub(crate) fn mixed_arguments(what: &str, at: Span, first: (Span, bool)) -> Diagnostic {
    let (message, note) = match what {
        "argument" => (
            "an argument given by position after one given by name",
            "a call gives its arguments by position first, then by name",
        ),
        "port" => (
            "ports connected both by position and by name",
            "an instance connects its ports all by position or all by name, `.*` among them",
        ),
        _ => (
            "parameters overridden both by position and by name",
            "an instance overrides its parameters all by position or all by name",
        ),
    };
    let found = Diagnostic::error(MIXED_ARGUMENTS, at, message).note(note);
    match first {
        (first, true) => found.label(first, "by name here"),
        (first, false) => found.label(first, "by position here"),
    }
}

pub(crate) fn declared_twice(name: &str, at: Span, first: Span) -> Diagnostic {
    Diagnostic::error(
        DECLARED_TWICE,
        at,
        format!("`{name}` is declared twice in one scope"),
    )
    .label(first, "first declared here")
}

pub(crate) fn abstract_object(class: &str, qualifier: SyntaxKind, at: Span) -> Diagnostic {
    let what = match qualifier {
        INTERFACE_KW => "an interface class",
        _ => "a `virtual` class",
    };
    Diagnostic::error(
        ABSTRACT_CLASS,
        at,
        format!("`{class}` is {what}, which has no objects"),
    )
    .note("construct an object of a class that extends or implements it")
}

pub(crate) fn pure_in_concrete(class: &str, member: &Name) -> Diagnostic {
    let name = &member.text;
    Diagnostic::error(
        ABSTRACT_CLASS,
        member.span,
        format!("`{name}` is `pure`, which only a `virtual` class declares"),
    )
    .note(format!("`{class}` is not `virtual`"))
}

/// `class` inherits `member` from `from`, where it is declared `pure`.
pub(crate) fn left_pure(class: &Name, member: &str, from: &str) -> Diagnostic {
    let name = &class.text;
    Diagnostic::error(
        ABSTRACT_CLASS,
        class.span,
        format!("`{name}` does not define `{member}`, which `{from}` declares `pure`"),
    )
    .note(format!(
        "define `{member}` in `{name}`, or declare the class `virtual`"
    ))
}

pub(crate) fn missing_body(class: &str, member: &Name) -> Diagnostic {
    let name = &member.text;
    Diagnostic::error(
        MISSING_BODY,
        member.span,
        format!("`{name}` is `extern` and has no body"),
    )
    .note(format!(
        "its body is written `{class}::{name}`, after the class and in the same scope"
    ))
}

pub(crate) fn built_in_method(method: &Name) -> Diagnostic {
    let name = &method.text;
    Diagnostic::error(
        BUILT_IN_METHOD,
        method.span,
        format!("`{name}` is a method of every class, which none can replace"),
    )
}

pub(crate) fn invalid_randc(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        INVALID_RANDC,
        at,
        format!("`{name}` is `randc`, where only a `rand` variable may stand"),
    )
    .note("a `randc` variable takes no `dist`, `soft` or `solve … before`")
}

pub(crate) fn unspecialized_class(class: &str, name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        UNSPECIALIZED_CLASS,
        at,
        format!("`{class}` has parameters, which `{class}::{name}` does not give"),
    )
    .note(format!(
        "`{class}#()::{name}` names it with the parameters' defaults"
    ))
}

pub(crate) fn undefined_type(name: &Name) -> Diagnostic {
    Diagnostic::error(
        UNDEFINED_TYPE,
        name.span,
        format!("`{}` is announced and never defined", name.text),
    )
    .note("the scope of a forward `typedef` has to define the type")
}

/// `direction` is a port's, or `None` for a net declared as one.
pub(crate) fn procedural_net_assignment(
    name: &str,
    direction: Option<SyntaxKind>,
    at: Span,
    declared: Span,
) -> Diagnostic {
    let found = Diagnostic::error(
        PROCEDURAL_NET_ASSIGNMENT,
        at,
        format!("`{name}` is a net, which a procedure cannot assign"),
    )
    .label(declared, "declared as a net here")
    .note("only a continuous assignment, a port or a `force` drives a net");
    match direction {
        None => found.help("declare it as a variable, with `logic` rather than a net type"),
        Some(OUTPUT_KW) => found.help(format!(
            "give the port a data type, as `output logic {name}`"
        )),
        // What an input or inout is connected to drives it.
        Some(_) => found,
    }
}

/// `declared` is where the input is declared, if in the file `at` is.
pub(crate) fn assigned_input(name: &str, at: Span, declared: Option<Span>) -> Diagnostic {
    let found = Diagnostic::error(
        ASSIGNED_INPUT,
        at,
        format!("`{name}` is an input, which only what it is connected to drives"),
    );
    match declared {
        Some(declared) => found.label(declared, "declared as an input here"),
        None => found,
    }
}

/// `what` says what is written, as "a call".
pub(crate) fn not_assignable(what: &str, at: Span) -> Diagnostic {
    Diagnostic::error(NOT_ASSIGNABLE, at, format!("{what} cannot be written"))
        .pointing("not a variable or a net")
        .note("what is written is a variable or a net, a select or a member of one, or a concatenation of them")
}

/// `what` says which kind of constant `name` is, as "a local parameter";
/// `declared` is where it is declared, if in the file `at` is.
pub(crate) fn assigned_constant(
    name: &str,
    what: &str,
    at: Span,
    declared: Option<Span>,
) -> Diagnostic {
    let mut found = Diagnostic::error(
        ASSIGNED_CONSTANT,
        at,
        format!("`{name}` is {what}, which cannot be written"),
    );
    if let Some(declared) = declared {
        found = found.label(declared, "declared here");
    }
    match what {
        "a genvar" => found.note("only a generate loop's header gives a genvar its values"),
        "a `const` variable" => found.note(
            "a `const` variable takes its value where it is declared, or a class's, declared without one, in its constructor",
        ),
        _ => found,
    }
}

pub(crate) fn invalid_enum_value(message: String, at: Span) -> Diagnostic {
    Diagnostic::error(INVALID_ENUM_VALUE, at, message)
}

pub(crate) fn invalid_return(problem: &str, at: Span) -> Diagnostic {
    Diagnostic::error(INVALID_RETURN, at, problem.to_string())
}

pub(crate) fn waits_in_function(what: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        WAITS_IN_FUNCTION,
        at,
        format!("a function cannot wait, as {what} does"),
    )
    .note("a function runs in no time; a task, or a `fork … join_none`, may wait")
}

pub(crate) fn packed_member_default(member: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        PACKED_MEMBER_DEFAULT,
        at,
        format!("`{member}` is a member of a packed struct, which takes no default"),
    )
    .note("a packed struct is one vector, so only a variable of it starts with a value")
}

pub(crate) fn specparam_outside_specify(name: &str, at: Span, declared: Span) -> Diagnostic {
    Diagnostic::error(
        SPECPARAM_OUTSIDE_SPECIFY,
        at,
        format!(
            "`{name}` is a `specparam`, which only a specify block or another `specparam` may use"
        ),
    )
    .label(declared, "declared here")
}

pub(crate) fn not_constant(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        NOT_CONSTANT,
        at,
        format!("`{name}` is named through the hierarchy, so is not a constant"),
    )
    .pointing("a hierarchical name")
    .note("the hierarchy is built from the constants, so they cannot read it")
}

/// `what` is "a net", "a variable" or "a port".
/// `declared` is where it is declared, if that is in the file `at` is in.
pub(crate) fn not_constant_value(
    name: &str,
    what: &str,
    at: Span,
    declared: Option<Span>,
) -> Diagnostic {
    let found = Diagnostic::error(
        NOT_CONSTANT,
        at,
        format!("`{name}` is {what}, so is not a constant"),
    );
    let found = match declared {
        Some(declared) => found.label(declared, "declared here"),
        None => found,
    };
    found.note("a constant is computed while elaborating, before any value is driven")
}

/// A warning, though the standard makes it an error: simulators take it,
/// and real code relies on `{'0, x}`.
pub(crate) fn unsized_concat(at: Span) -> Diagnostic {
    Diagnostic::warning(
        UNSIZED_CONCAT,
        at,
        "an unsized literal cannot be part of a concatenation",
    )
    .pointing("no width written")
    .note("a concatenation is as wide as its operands, so each must have a width")
    .help("write the width meant, as `1'b1`")
}

pub(crate) fn empty_select(width: i64, at: Span) -> Diagnostic {
    Diagnostic::error(
        EMPTY_SELECT,
        at,
        format!("an indexed part-select is at least one bit wide, but this one is {width}"),
    )
}

/// `[from:to]` of what is declared `[left:right]`, the other way round.
pub(crate) fn reversed_select(
    (from, to): (i64, i64),
    (left, right): (i64, i64),
    at: Span,
) -> Diagnostic {
    Diagnostic::error(
        REVERSED_SELECT,
        at,
        format!("select [{from}:{to}] runs against the declared range, [{left}:{right}]"),
    )
    .pointing("the ends are reversed")
    .note("the first end of a select is the one nearer the left bound of what it selects from")
}

/// `index` outside an array's range `[left:right]`, or with `slice`, the
/// elements of a slice from one end to the other.
pub(crate) fn index_out_of_range(
    index: i64,
    slice: Option<(i64, i64)>,
    (left, right): (i64, i64),
    at: Span,
) -> Diagnostic {
    let message = match slice {
        None => format!("index {index} is outside the array's range, [{left}:{right}]"),
        Some((from, to)) => {
            format!("slice [{from}:{to}] reaches outside the array's range, [{left}:{right}]")
        }
    };
    Diagnostic::error(INDEX_OUT_OF_RANGE, at, message).pointing("no element has this index")
}

/// A pattern given to an unpacked array or a struct without one item for
/// each element or member.
pub(crate) fn pattern_count(items: usize, wanted: usize, target: &Ty, at: Span) -> Diagnostic {
    Diagnostic::error(
        INCOMPATIBLE_TYPE,
        at,
        format!("a pattern of {items} items does not convert to `{target}`"),
    )
    .pointing(format!("`{target}` takes {wanted}"))
    .note("a positional pattern has one item for each element or member, each a pattern of its own where that is one too")
}

pub(crate) fn incompatible_type(
    source: &Ty,
    target: &Ty,
    reason: &str,
    pointing: String,
    at: Span,
) -> Diagnostic {
    let found = Diagnostic::error(
        INCOMPATIBLE_TYPE,
        at,
        format!("a `{source}` does not convert to `{target}`"),
    )
    .pointing(pointing)
    .note(reason);
    match target {
        Ty::Packed(Packed {
            shape: Shape::Enum(ty),
            ..
        }) if ty.name.is_some() => found.help(format!("cast it, as `{target}'(…)`")),
        _ => found,
    }
}

pub(crate) fn invalid_operand(op: &str, operand: &Ty, at: Span) -> Diagnostic {
    Diagnostic::error(
        INVALID_OPERAND,
        at,
        format!("`{op}` does not take a `{operand}`"),
    )
}

pub(crate) fn multiple_drivers(message: String, at: Span) -> Diagnostic {
    Diagnostic::error(MULTIPLE_DRIVERS, at, message)
        .note("a `uwire`, or a variable an `always_comb`, `always_ff`, `always_latch`, continuous assignment or output drives, may have no other driver")
}

/// `task` run in the body at `path`, saying `message` if sema knows what it
/// says.
pub(crate) fn elaboration_task(
    task: &str,
    message: Option<String>,
    path: &str,
    at: Span,
) -> Diagnostic {
    let text = (message.filter(|it| !it.is_empty()))
        .unwrap_or_else(|| format!("`{task}` while elaborating"));
    let diagnostic = match task {
        "$warning" => Diagnostic::warning(ELABORATION_WARNING, at, text),
        _ => Diagnostic::error(ELABORATION_ERROR, at, text),
    };
    diagnostic.pointing(format!("`{task}` in `{path}`"))
}

/// An error if `error`, else a warning.
fn unsupported(code: Code, at: Span, message: String, error: bool) -> Diagnostic {
    match error {
        true => Diagnostic::error(code, at, message),
        false => Diagnostic::warning(code, at, message),
    }
}

/// A region holding `what`, which sema leaves opaque.
pub(crate) fn unread_region(what: &str, at: Span, error: bool) -> Diagnostic {
    let message = format!("astli does not read {what}");
    unsupported(UNSUPPORTED_CONSTRUCT, at, message, error)
        .pointing("not read")
        .note("nothing it declares or does is checked, and a name in it may stand for anything")
}

/// A region that holds nothing, of `what`.
pub(crate) fn untyped_region(what: &str, at: Span, error: bool) -> Diagnostic {
    let message = match what {
        "a paren expression" => "astli does not type empty parentheses".to_string(),
        "a bind pattern" => "astli does not type a pattern's variable here".to_string(),
        _ => format!("astli does not type {what}"),
    };
    unsupported(UNSUPPORTED_CONSTRUCT, at, message, error)
        .pointing("no type")
        .note("what is checked by its type is not")
}

/// What `named` is where it stands has no type sema gives it.
pub(crate) fn untyped(named: &Named, at: Span, error: bool) -> Diagnostic {
    let (code, message) = match named {
        Named::Construct(what, callee) => (
            UNSUPPORTED_CONSTRUCT,
            construct("type", what, callee.as_deref()),
        ),
        Named::Limit => (
            EVALUATION_LIMIT,
            "astli stops typing this at a limit".to_string(),
        ),
    };
    let found = unsupported(code, at, message, error).note("what is checked by its type is not");
    limit(found, code)
}

/// What `named` is where it stands has no value sema gives it.
pub(crate) fn unevaluated(named: &Named, at: Span, error: bool) -> Diagnostic {
    let (code, message) = match named {
        Named::Construct(what, callee) => (
            UNSUPPORTED_CONSTRUCT,
            construct("evaluate", what, callee.as_deref()),
        ),
        Named::Limit => (
            EVALUATION_LIMIT,
            "astli stops evaluating this at a limit".to_string(),
        ),
    };
    let found = unsupported(code, at, message, error).note("what its value decides is not checked");
    limit(found, code)
}

/// `name`, whose type is `what`, which sema does not type.
pub(crate) fn declared_untyped(name: &str, what: &str, at: Span, error: bool) -> Diagnostic {
    let message = format!("astli does not type `{name}`, {what}");
    unsupported(UNSUPPORTED_CONSTRUCT, at, message, error)
        .note("what is checked by its type is not")
}

/// `name`, whose type sema stops working out at a limit.
pub(crate) fn declared_past_limit(name: &str, at: Span, error: bool) -> Diagnostic {
    let message = format!("astli stops typing `{name}` at a limit");
    let found = unsupported(EVALUATION_LIMIT, at, message, error)
        .note("what is checked by its type is not");
    limit(found, EVALUATION_LIMIT)
}

/// The generate block at `at`, or in what is named there, is one more than
/// the [`Elaboration::BLOCKS`] a walk of the design enters.
pub(crate) fn too_many_blocks(at: Span) -> Diagnostic {
    let message = "the design builds more than a million generate blocks, where astli stops";
    unsupported(EVALUATION_LIMIT, at, message.to_string(), true)
        .pointing("the limit is reached here")
        .note("nothing in the generate blocks past the limit is checked")
}

/// "astli does not `verb` `what`", or the subroutine `callee` it calls.
fn construct(verb: &str, what: &str, callee: Option<&str>) -> String {
    match (what, callee) {
        ("a method", Some(callee)) => format!("astli does not {verb} the method `{callee}`"),
        ("a system function", Some(callee)) => format!("astli does not {verb} `{callee}`"),
        ("a format specifier", Some(callee)) => {
            format!("astli does not {verb} a format specifier `{callee}` is given")
        }
        ("a statement", Some(callee)) => {
            format!(
                "`{callee}` runs a statement astli does not, so astli does not {verb} this call"
            )
        }
        _ => format!("astli does not {verb} {what}"),
    }
}

/// `found`, of `code`, with what the limits are where it is one.
fn limit(found: Diagnostic, code: Code) -> Diagnostic {
    match code == EVALUATION_LIMIT {
        true => found.note(
            "astli runs a constant function for at most a million statements and 64 nested calls, \
             unrolls a generate loop for at most 65,536 blocks, and holds at most 16,777,216 bits in a value",
        ),
        false => found,
    }
}

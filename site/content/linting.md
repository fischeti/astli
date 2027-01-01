---
description: "astli lint is a SystemVerilog linter with Verible-compatible rule names: likely bugs, simulation and synthesis mismatches, and naming style."
---

# Linting

`astli lint` reports likely bugs, constructs that synthesize differently from how they simulate, and departures from a naming style.

```sh
astli lint top.sv                       # Lint one file
astli lint -f src.f                     # Lint the files a filelist names
astli lint                              # Lint the current package and its dependencies
astli lint --warn restriction rtl/*.sv  # Turn on a rule group as warnings
astli lint --list                       # List every rule, its group, its level, and its options
```

Most rules read each file [as written](design.md): without expanding includes or macros, and in every branch of an `` `ifdef ``.

A finding at `deny` is an error and fails the run with exit code 1. A finding at `warn` is printed and does not fail the run. `allow` turns the rule off.

## Rule groups and levels

Every rule belongs to a group, which gives it its default level:

| Group | Default | What it holds |
| :--- | :---: | :--- |
| `correctness` | `deny` | Definite bugs, such as a blocking assignment in `always_ff` or in an `always` that waits for edges, a variable written with both `=` and `<=` in one block, or a `case` item listed twice. |
| `suspicious` | `warn` | Legal code that is usually a mistake, such as `always @*`, or a `case` whose items leave a value unmatched. |
| `lowrisc` | `warn` | The conventions of the [lowRISC style guide](https://github.com/lowRISC/style-guides/blob/master/VerilogCodingStyle.md): naming, layout, and a `default` item in a `case`. |
| `restriction` | `allow` | Policies a project may choose, such as one module per file, a module or package in every `.sv` file, or `begin`/`end` around every body. |
| `portability` | `allow` | Legal SystemVerilog that a tool you may run rejects, such as a cast of an assignment pattern, which Verilator rejects. Each rule names the tool, and its version and error where these are known. |

A rule that matches a check in [Verible](https://github.com/chipsalliance/verible) has Verible's name. The [lint rule reference](reference/lint-rules.md) lists every rule.

`--allow`, `--warn` and `--deny` take a group or a rule. A rule named on its own wins over its group:

```sh
# Silence lowRISC style, but keep parameter naming as a warning
astli lint --allow lowrisc --warn parameter-name-style rtl/*.sv
```

## Applying fixes

Some rules carry a fix, and `--fix` writes it into the file:

```sh
astli lint --fix rtl/*.sv
astli fmt rtl/*.sv          # Lay out what the fixes changed
```

A fix doesn't change what the code means. It only rewrites the text it has to, so run `astli fmt` afterwards. A rule that is allowed or waived applies no fix.

| Rule | Fix |
| :--- | :--- |
| `forbid-reg` | Replaces `reg` with `logic` |
| `uvm-macro-semicolon` | Removes the `;` after a UVM macro |
| `endif-comment` | Adds `// NAME` after an `` `endif `` |
| `end-label` | Adds `: name` after `endmodule`, `endfunction` and the other closing keywords that take a label |
| `legacy-generate-region` | Removes `generate` and `endgenerate` |
| `comparison-parentheses` | Parenthesizes a comparison inside `&&` or `\|\|`, as `(a == b) && c` |
| `mixed-operator-parentheses` | Parenthesizes the operator that binds tighter, as `a \|\| (b && c)` |
| `explicit-static` | Adds `static` before the variable's type |
| `assignment-pattern-cast` | Writes the typed pattern, as `s_t'{f: 1}` for `s_t'('{f: 1})` |
| `unused-waiver` | Removes the name from `astli_allow`, or the whole attribute with its last name |
| `parenthesized-member-select` | Removes the parentheses before a `.`, as `s.f` for `(s).f`, where they hold only a name or a select of one |

## Rules that read the whole design

Some rules need to know whether a name is used anywhere in the design, what a parameter's value is, or which ports the module an instance names declares. When any of them is on, `astli lint` reads the whole design, as [`astli check`](checking.md) does:

- `unused-signal`: a signal or input nothing reads. The arguments and variables of a function or task count too, also in a package, but not those of a class's methods.
- `undriven-signal`: a signal something reads and nothing drives.
- `unused-parameter`: a parameter its module never uses.
- `unused-type`: a typedef, or the enum, struct or union it names, that no name uses. An enum with a member that is read is used.
- `unused-subroutine`: a function or task nothing calls, or exports through a modport or DPI.
- `unused-genvar`: a `genvar` declared apart from its loop, which no loop uses.
- `unused-import`: an import nothing uses.
- `unconnected-input`: an input or inout an instance leaves out of its connections, so it floats. A port with a default value, or one written `.port()` to leave it open on purpose, is not reported, nor is an output.
- `shadowed-declaration`: a declaration hiding one of the same name around it, or one a wildcard import brings in.
- `always-ff-registers-only`: logic in an `always_ff` beyond what a flop takes: a reset, a clear and an enable.
- `implicit-net`: a name nothing declares, connected to a port or assigned with `assign`, which declares a one-bit net, as a misspelling does. Under `` `default_nettype none `` it declares nothing, and [`astli check`](checking.md) reports it instead.

With `--top`, or without it in a package with [`[top.NAME]`](reference/manifest.md#topname) tables, which a plain run then builds from, each under its own defines, these rules report only on the files the tops reach. Style rules still read every file.

The unused and undriven rules skip a name that contains `unused` (by default; see below), a signal a macro declares, and a signal used through a hierarchical path such as `u_core.valid`. If a name might be declared somewhere `astli` can't see, such as a UVM base class, it counts as used.

A name containing `unused`, in any case, is the lowRISC way to say a signal is meant to be left alone, as in `logic unused_spare;`. A project that marks such names another way sets `ignore` for these rules, each of which takes it:

```toml
[lint.rules.unused-signal]
ignore = ["*_nc", "dummy_*", "*unused*"]

[lint.rules.unused-parameter]
ignore = ["*unused*", "Dummy*"]
```

`unused-type`, `unused-subroutine` and `unused-genvar` take it the same way.

`unused-type` and `unused-subroutine` leave out what an included file declares. A header of types or helpers is shared by the modules that include it, and one that does not use all of it is how such a header is meant to be used.

Each entry is a [pattern](#naming-styles), matched ignoring case. Your list replaces the default `["*unused*"]`, so list `*unused*` too if you want to keep it, and `ignore = []` skips no name.

In this mode, code that doesn't parse is a `not-parsed` error, as it is in `astli check`.

## Case, latch and process checks

What a `case` matches, which paths a process leaves and what it reads often depend on the parameters an instance is given, so these rules judge each instance a top builds, with its parameters, and need a top, as the [width checks](#width-checks) do:

- `case-incomplete`: a `case` without a `default` whose items leave a value of its selector unmatched, such as a member of its enum.
- `case-overlap`: a `case` item the items before it already match, or in a `unique` case, one that shares a value with an item before it.
- `inferred-latch`: a variable an `always_comb` or `always @*` assigns on some paths and not on another, so that it keeps its old value in a latch.
- `incomplete-sensitivity`: an `always @(a)` that also reads `b`. A simulation doesn't run it when only `b` changes, while the hardware follows both.
- `read-before-write`: an `always_comb` that reads a variable and assigns it further down. It doesn't run again when a variable it assigns itself changes, so a simulation reads the old value, while the hardware reads the new one.

```sv
always_comb begin
  valid_o = hit;               // read-before-write: `hit` is the value of the last run
  hit     = (tag_i == tag_q);
end
```

A `case` is judged only where its values are few: an enum's members, or a selector of at most 16 bits. An item whose value `astli` can't work out may match anything, so the `case` isn't reported as incomplete, and the item is never found to overlap another. A generate branch no instance builds is not judged.

`inferred-latch` reads the hardware a top builds, so a branch a parameter turns off counts for nothing. A `case` without a `default` keeps a value only if some value of its selector matches no item, and a `unique` or `priority` `if` or `case` never does. A default assignment at the top of the process silences the rule. A variable that nothing reads but the process itself, after assigning it, is a temporary, not a latch. A process `astli` can't work out is not judged; [`check --synthesis`](checking.md#tops-that-are-synthesized) lists those.

`incomplete-sensitivity` reads the same hardware. A signal that nothing changes, such as a table filled by an `initial`, doesn't need to be in the list, nor does one the process writes itself. Processes that wait for a clock edge are not judged, and `always_comb` needs no list at all.

`read-before-write` reads the same hardware too, bit by bit and with loops unrolled, so `carry[i+1] = carry[i] & a[i]` in a loop that counts up is fine. A variable left unassigned on some path is `inferred-latch`'s.

## Clock and reset checks

These rules follow each clock and reset through the instances a top builds, so they need a top. They are in the `restriction` group, off by default, since most designs have a few places that do these things on purpose: turn one on, and waive it in the cells and reset controllers that may.

- `reset-in-logic`: a reset gated with another signal, driven by logic, read as data in an expression, or enabling a register its process does not reset. Choosing between two resets with a mux, as for a scan test, is fine.
- `reset-kind`: a register that resets the other way than the project's, which `kind` names. It reports nothing until you set it.
- `forbid-derived-clock`: a clock that a gate, a mux or a divider makes. An inverted clock is fine.
- `clock-crossing`: a register whose data a register on another clock takes without a synchronizer, or that resets one there. See [Clock crossings](#clock-crossings).

```sv
always_ff @(posedge clk_i or negedge rst_ni) begin
  if (!rst_ni) valid_q <= 1'b0;
  else valid_q <= valid_i;
end
assign ready_o = ready_i && rst_ni;  // reset-in-logic: reset `rst_ni` read by logic
```

```toml
[lint]
warn = ["reset-in-logic", "reset-kind", "forbid-derived-clock"]

[lint.rules.reset-kind]
kind = "async"  # or "sync", or "all-async"
```

No name says what is a reset. It is a signal that at least one register takes as its asynchronous reset, so a synchronous reset is known only where the same signal resets another register asynchronously. `kind = "all-async"` closes that gap for a project that resets every register: it reports each register without an asynchronous reset, whether it resets synchronously or not at all. It also reports the data registers of a pipeline or a FIFO that go without a reset on purpose, so waive those. A memory, which an index writes, has no reset to take and is not reported, nor is code `astli` can't work out.

### Clock crossings

`clock-crossing` reports data that goes from one clock to another. Only one case is safe by itself: a single bit that goes through two flops in a row on the receiving clock, where nothing but the second flop reads the first.

```sv
always_ff @(posedge clk_a_i) req_q <= req_i;     // clock-crossing, marked here where the data comes from
always_ff @(posedge clk_b_i) busy_q <= req_q;    // the problem: one flop alone reads `req_q`

always_ff @(posedge clk_a_i) ack_q <= ack_i;
always_ff @(posedge clk_b_i) sync_q <= {sync_q[0], ack_q};  // two flops: fine
```

A bus, a bit made by logic of several registers, a handshake and an asynchronous FIFO are all reported, since `astli` can't tell a right one from a wrong one. You name the modules that hold them, and the clocks that belong together, in `astli.toml`:

```toml
[lint]
warn = ["clock-crossing"]

[lint.rules.clock-crossing]
safe = ["cdc_*", "prim_flop_2sync", "otp_ctrl.fuses_o"]

[top.chip.clocks]
main = ["clk_i", "clk_bus_i"]
spi  = ["u_spi.u_clk_mux.clk_o"]
```

- **`safe`** lists modules, or a signal of a module, each spelled out or with a `*`. Nothing inside such a module is reported, and any clock may read what comes out of it. Name a single signal for a value that stays constant while it is used, such as a configuration register. `astli` doesn't check that a module you name is right.
- **`clocks`** of a top gives a name to the signals that carry one clock, by their paths below the top. Signals under one name are synchronous to each other. Any clock you don't list is a clock of its own, and two clocks are always taken as asynchronous.

You need to name fewer clocks than you may expect. A divided or gated clock already belongs to the clock it comes from. A clock behind a mux, as for a scan test, begins at both inputs of the mux, so name the output of the mux.

An asynchronous reset crosses too: a register that resets registers of another clock releases them at a time their clock doesn't know. That is reported unless the registers it resets are the flops of a reset synchronizer, two in a row on the receiving clock, whose output then resets the rest. A reset that comes straight from an input of the top is not reported.

There is one finding for each register that sends data and each clock that receives it, however many registers receive it: a configuration register that a hundred others read needs one fix or one waiver, not a hundred. So the finding marks the register that sends the data, and a waiver goes there. The message names the first register that receives it, whose line is marked too if it is in the same file. A register that receives data from several others counts only for the first, so fixing one crossing may show another. The clock of an input of the top isn't known, so data from an input is never reported.

## Width checks

`width-expand` and `width-trunc` report an assignment, an initialiser, a parameter's value, a connection, an argument, a `return` or a comparison that widens or truncates a value. A width often depends on the parameters an instance is given, so these rules need a top:

```sh
astli lint -f design.f --top chip_top
```

Each finding names the instance path where the mismatch occurs. A signal reached through an instance, a generate block or an interface, such as `u_sub.y`, `g_lane[2].valid` or `bus.data`, has the width that instance gives it.

A package has no parameters, so what it declares has the same widths wherever it is imported. Its parameters and functions are checked once, whether or not a top uses them, and a finding there names the package. This holds for every rule that needs a top.

Some code is left alone on purpose:

- A small literal takes the width of the expression it is in, as in `count <= count + 1` or `data = 0`.
- A concatenation that catches the carry, as in `{carry, sum} = a + b`.
- A sized left shift into a wider destination.

`real-conversion`, which needs a top too, reports a `real`, `shortreal` or `realtime` given to an integral target in the same places, which rounds it to the nearest integer. A time literal is a `realtime` in its time unit, so `localparam int Delay = 1.5ns;` is reported. A cast such as `int'(r)` or `$rtoi(r)`, `$floor` and `$ceil`, and a constant whose value is a whole number, such as `1e6` or `2ns`, are left alone.

Two more rules read the widths a top builds, and report what has the same result whatever the signals hold:

- `constant-comparison`: an unsigned value compared with a literal `0` by `>=` or `<`, as in `a >= 0`; a constant outside what the other side's width can hold, as in `a == 16` with a 4-bit `a`; or the same signal on both sides, as in `b == b`. A comparison of two constants, such as two parameters, is left alone, and so is `a >= Base` where a parameter `Base` is 0, or `a[m] == a[0]` in the iteration of a generate loop where `m` is 0.
- `shift-overflow`: a shift by a constant at least as wide as what its operand is computed at, as in `y = a << 8` with an 8-bit `y`, which is always 0. A shift whose amount a parameter sets is reported only in the instances where it shifts every bit out.

Neither rule reports what a branch the parameters rule out holds, in a generate `if`, a procedural `if` or a `?:`.

## Select checks

`select-out-of-range` reports a bit-select, part-select or index with constant bounds that reaches outside the range of the vector or array it selects from, as in `v[W]` for a `logic [W-1:0] v`. The standard reads such a select as `x` and drops a write to it, so it is legal, but it is almost always an off-by-one. Like the width checks, it needs a top, and names the instance path where the range is too small.

A select a constant condition guards is left alone, as in `I < N ? v[I] : '0` or `if (I < N)` in a generate loop, and so is a select whose index isn't a constant. A constant index outside an unpacked array of constants is an error that [`astli check`](checking.md) reports instead.

## Signedness checks

`mixed-signedness` reports an operator whose operands differ in signedness, as in `a < b` for a signed `a` and an unsigned `b`. An expression is signed only if all its operands are, so `a` is read as unsigned: `-1 < 0` is false, and where `a` is widened, it is extended with zeros rather than its sign. Like the width checks, it needs a top.

It reports an ordering such as `<`, a division or a remainder, which reads a negative `a` as a large number, and any other operator, `==` included, or `?:` only where `a` is widened into bits that are kept, as in `a + b` given to a wider target. A signed constant that is not negative, such as `a < 3`, reads the same either way and is left alone, and so is a loop's counter, a count such as `q.size()`, and a fill such as `'1`.

An unsigned value given to a signed target of the same width, as in `y = b`, turns its top bit into the sign. That is often deliberate, so it is reported only with the `conversions` option:

```toml
[lint.rules.mixed-signedness]
conversions = true
```

## Hidden declarations

`shadowed-declaration` reports a net, variable, parameter or genvar named as one a scope around it declares, in the same module, or as one that a wildcard `import pkg::*` brings in. Inside, the name means the inner declaration, so a write meant for the outer one goes to the inner and nothing says so:

```systemverilog
logic [3:0] tmp;
always_comb begin
  logic [3:0] tmp;   // hides the module's tmp
  tmp = a;
end
assign y = tmp;      // never written
```

A name declared below the inner one is not yet there to be hidden, and a subroutine's formal named as a signal around it is common and mostly harmless, so it is reported only with the `formals` option:

```toml
[lint.rules.shadowed-declaration]
formals = true
```

## System task names

`unknown-system-name` reports a system task or function that the standard does not name, such as `$sformtf`, with the nearest name that it does. The standard lets a simulator or a PLI library add names of its own, so the rule knows only those of the standard, plus the waveform dumpers' (`$fsdb*`, `$vcdplus*`, `$wlf*`, `$shm_*`) and the transaction recording that UVM calls on Questa. A project lists what else it uses in `allow`:

```toml
[lint.rules.unknown-system-name]
allow = ["$acme_log", "$shm_*"]
```

Each entry is a name, or a pattern with a `*` for the rest of it. Your list replaces the default, so list the dumpers' names too if you use them, and `allow = []` reports every name the standard does not have. `$psprintf` and `$srandom` are `invalid-system-task-function`'s.

## Conditional macros

Each macro that an `` `ifdef ``, `` `ifndef `` or `` `elsif `` tests is one more build configuration to compile and test. `conditional-macro`, a `restriction` rule, reports a macro the project hasn't listed in `allow`, which is empty by default:

```toml
[lint.rules.conditional-macro]
allow = ["SYNTHESIS", "VERILATOR", "COMMON_CELLS_ASSERTS_OFF", "TARGET_*"]
```

A macro that the file `` `define ``s itself, such as an include guard, is never reported. One that an included header defines is, since the rule reads one file. In `` `ifdef (A && !B) `` each name is checked on its own. A conditional inside a macro's body or argument isn't checked, since the name it tests may be pasted together from the macro's arguments.

## Forbidden constructs

Some restriction rules forbid what a project writes only one way. `forbid-assertion` reports an `assert`, `assume`, `cover`, `restrict` or `expect` written bare, for a project whose assertions go through its own macros; neither a macro's definition nor what a call passes it is reported. `forbid-attribute` and `forbid-macro` report the attributes and macros named in `names`, which is empty until you set it:

```toml
[lint]
warn = ["forbid-assertion", "forbid-attribute", "forbid-macro"]

[lint.rules.forbid-attribute]
names = ["clock"]  # (* clock = "clk_i" *)

[lint.rules.forbid-macro]
names = ["*ASSERT*", "*ASSUME*"]  # every library's assertion macros
allow = ["PRJ_*"]                 # but the project's own
```

Each entry is a name, or a pattern with a `*` for at least one character, matched in the case written: `ASSERT_*` does not match `` `ASSERT `` itself. A name `allow` matches is never reported, though `names` matches it too, since a pattern can only include names. `forbid-macro` reports each use of a macro, not its `` `define `` or an `` `ifdef `` on it, nor a use inside another macro's definition. `forbid-attribute` never reports `astli_allow`. To let bare assertions through under a formal harness, set the rule's level by path in `[lint.paths]`.

## Doc comments

`missing-doc-comment`, a `restriction` rule, reports a module, and each parameter of a module that an instance can set, without a doc comment: a line comment starting with `///`, directly above it or at the end of its line.

```systemverilog
/// Counts enabled cycles and wraps at 2**Width.
module counter #(
  /// Counter width in bits; at least 1.
  parameter int unsigned Width = 8,
  parameter int unsigned Step  = 1   /// How far one cycle counts.
) (...);
```

Plain `//` comments and attributes may stand between a doc comment and what it documents, but a blank line may not, so a file's licence header documents nothing. A block comment, or a banner of `////`, is no doc comment. A parameter an instance can set is one in the `#(...)` list, or without such a list, one the body declares with `parameter`; a `localparam` is never reported. In a parameter list, a comment above `parameter int A = 1, B = 2` documents `A` alone, since `B` is an element of its own; in the body, it documents both.

`items` says what needs a doc comment, and `marker` what a doc comment starts with:

```toml
[lint]
warn = ["missing-doc-comment"]

[lint.rules.missing-doc-comment]
items = ["parameter"]  # modules may go without
marker = "//!"
```

## Portability

The `portability` rules report legal SystemVerilog that some tool rejects, each with the rewrite every tool accepts. Turn them on when the tool is one you run, so you find out from `lint` rather than late in a long run:

```toml
[lint]
warn = ["portability"]
```

Each rule names the tool that rejects the construct: with the version and error where it was reproduced, or as reported where it couldn't be. A rule whose tool has since been fixed is dropped.

`assignment-pattern-cast` reports a cast of an untyped assignment pattern, `s_t'('{f: 4'h1})`, which Verilator 5.054 rejects with "Assignment pattern member not underneath a supported construct: CAST". Its fix writes the typed pattern, `s_t'{f: 4'h1}`, which means the same.

`assignment-pattern-key` reports a key of an assignment pattern that is a scoped name, by a package, `$unit` or a class, as in `'{p::A: 1, p::B: 2}`, or a cast, as in `'{int'(0): 3}`, which Synopsys VCS or RTL Architect was reported to reject (version unknown, not reproduced). It is reported wherever it is written, testbenches and assertions included, since a tool rejects it in reading the pattern. Import the names and key by the bare name, `'{A: 1, B: 2}`, or write the items by position, `'{1, 2}`. Plain names, literals, `default` and type keywords such as `int` are not reported. There is no fix: an import changes what names mean around the pattern, and writing by position needs the keys' values.

`assignment-pattern-port` reports an untyped assignment pattern connected to a port of an instance, by name or by position, `.cfg_i('{default: '0})`, which Synopsys VCS or RTL Architect was reported to reject (version unknown, not reproduced). Write a typed pattern of the port's type, `cfg_t'{default: '0}`, or connect a signal of that type. A parameter's value and a subroutine's argument are not reported.

`bit-counting-function` reports `$onehot`, `$onehot0` and `$countones` in logic that is synthesized, as in `assign oh = $onehot(d_i);`, which Synopsys VCS or RTL Architect was reported to reject (version unknown, not reproduced). Count the bits in a function of your own, or in a library's cell. The functions are fine in assertions and simulation code, so the rule reads only the hardware built below a top with [`synthesis = true`](checking.md#tops-that-are-synthesized), and without one it reports nothing:

```toml
[top.my_chip]
synthesis = true
```

A call whose operand is a constant, such as a parameter, is not reported.

`parenthesized-member-select` reports a member selected from a parenthesized expression, `(s).f`, which Synopsys VCS or RTL Architect was reported to reject (version unknown, not reproduced), and which Verible's parser rejects with `syntax error at token "."`. Whether `f` is a field, a method or an interface's signal is not known to `lint`, so any `.name` after the parentheses is reported. Assign the expression to a signal and select from that. Where the parentheses hold only a name or a select of one, as in `(a[1]).f`, they change nothing, and the fix removes them.

`type-operator` reports `type(...)` anywhere but as a type parameter's value, as in `var type(a) b;`, a typedef, a cast or a comparison of types, which Synopsys VCS or RTL Architect was reported to reject (version unknown, not reproduced). Name the type instead, through a `typedef` or the type the operand was declared with. The default of a type parameter, `parameter type T = type(a)`, and a type parameter's value in a `#(...)`, `#(.T(type(a)))`, are not reported.

## Waivers

`(* astli_allow *)` waives rules for the construct it is attached to and everything inside it:

```systemverilog
(* astli_allow = "always-ff-non-blocking" *)
always_ff @(posedge clk_i) begin
  q = d;
end
```

It takes a comma-separated list of rules and groups, such as `(* astli_allow = "lowrisc, unused-signal" *)`. A name that isn't a rule or a group is a warning.

A name that waived nothing is reported as `unused-waiver`, so a waiver doesn't outlive the code it was written for. Only a rule that ran is judged: one allowed at that path, or a rule that reads the design in a run that didn't read it, says nothing of what it would have found. A group is judged by its rules that ran. `--fix` removes the name, and the attribute with its last name. The language server doesn't report it.

In an editor, the language server offers a finding's waiver as a quick fix, on the smallest construct around it.

For code you can't annotate, such as vendored IP or generated files, `[lint.paths]` in `astli.toml` sets levels by path:

```toml
[lint]
warn = ["restriction"]

[lint.paths]
"hw/vendor/**" = { allow = ["lowrisc"] }
"hw/dv/**/dv_macros.svh" = { allow = ["macro-name-style"] }
```

Paths are relative to the directory that holds `astli.toml`. In a [workspace](workspaces.md#one-style), a member's levels and waivers apply over the root's.

## Naming styles

The naming rules default to the lowRISC conventions. To use another convention, configure the rule under `[lint.rules.<rule>]` rather than turning it off:

```toml
# Ports start with their direction: i_data, o_valid, io_pad
[lint.rules.port-name-suffix]
input  = ["i_*", "ni_*"]
output = ["o_*"]
inout  = ["io_*"]

[lint.rules.instance-name-style]
patterns = ["u_*"]

[lint.rules.signal-name-style]
case = ["camelCase"]
```

A pattern has a `*`, which stands for any part of the name, such as `gen_*`, `*_i` or `*_if_*`. What lies between the pattern's text at its start and at its end must not be empty, and it must be in one of the cases listed: `lower_snake_case`, `ALL_CAPS`, `CamelCase` or `camelCase`. An entry without a `*` names one name exactly, and the cases do not apply to it, since no part of it is left to check: `patterns = ["u_"]` asks for an instance named `u_` and nothing else, so a forgotten `*` shows as a finding on every instance. An option you set replaces its default instead of adding to it.

`{package}` in a pattern stands for the name of the package being linted, so a convention of prefixing names with the block's name is written once:

```toml
[lint.rules.instance-name-style]
patterns = ["{package}_*"]
```

In a package named `fifo`, this asks for `fifo_*`. Set in a [workspace](workspaces.md#one-style) root, it means each member's own name in that member. It works in every option that holds patterns: `patterns`, `port-name-suffix`'s lists, `ignore` and `allow`. A pattern with `{package}` is an error when the package has no `name`, when the pattern, the name in place, matches no SystemVerilog identifier (`{package}_*` in a package named `common-cells`, since an identifier holds no `-`, or in one named `3d_link`, since an identifier begins with no digit, though `blk_{package}_*` is fine there), or when the files are in no package at all.

Where each block's top is named after the block and everything else starts with its name, list both:

```toml
[lint.rules.module-name-style]
patterns = ["{package}", "{package}_*"]
```

In a package named `dma`:

```systemverilog
module dma;        // matches "{package}"
module dma_ctrl;   // matches "{package}_*", `ctrl` checked against `case`
```

The [lint rule reference](reference/lint-rules.md#options) lists the options each rule takes, with their defaults, and `astli lint --list` prints them under each rule.

## Sharing a style (`extends`)

A team can keep its lint configuration in a package of its own:

```toml
# acme-style/astli.toml
[package]
name = "acme-style"

[lint]
warn = ["restriction"]

[lint.rules.port-name-suffix]
input  = ["i_*"]
output = ["o_*"]
```

A project depends on that package as a dev-dependency and extends it:

```toml
[dev-dependencies]
acme-style = { git = "https://git.acme.com/hw/style", version = "1.2" }

[lint]
extends = "acme-style"
allow = ["module-filename"]
```

As a dev-dependency, the style isn't fetched by packages that depend on the project, and `astli.lock` pins its version. Anything the project's own `astli.toml` sets wins over the style, and `[lint.paths]` applies on top of both. `extends` also takes a path to a directory or a TOML file, such as `extends = "../common/lint.toml"`.

## Output for tools

`--diag short` prints one `file:line:col: severity[code]: message` line per finding. `--diag json` writes one JSON record per finding, including any fix. See [Diagnostic formats](reference/diagnostics.md).

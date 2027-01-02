# The word IR

The hardware each module of an elaborated design describes, as a graph:
its ports and signals, what drives them, and its instances. It is the lowest
of the levels [D23](plan.md#4-decisions) gives a design, in `astli-ir`,
lowered from the typed bodies of `astli-sema` ([`sema.md`](sema.md)). The
crate's docs say what each type is; this says what the graph promises, how
the language maps to it, and why.

```text
HIR ──▶ typed body ──▶ word IR ──▶ check, structural lint, clocks and resets,
        behavioural     hardware    plain Verilog, tools outside astli
```

## What it promises

- **It is whole.** Every driver of a signal is a node that writes it or an
  instance, and every process, assignment, gate and instance built is there.
  A process gives a node for each part it writes that is driven differently,
  and one for each statement of it that only simulation runs. What is not
  lowered is an opaque node that lists the bits it reads and writes.
- **What is lowered is exact.** A value computes what the RTL computes under
  synthesis semantics. Where a node is not sure, it is opaque; nothing in
  between is marked or guessed.
- **It has one form per construct.** Nothing is optimised, but that an
  operation on constants is folded and a variable that both sides of a
  branch leave with the same value, or the same operation on the same
  values, gets no mux.
- **It names what it comes from.** Signals and instances keep their names
  through the blocks and interfaces they stand in, `gen_lane[0].bus.valid`,
  spelled as escaped identifiers where they must be, so no two are alike.
  Each node and value has a `Source`: its frame, its file and its span.

`Modules` gives a design's modules, each made when it is asked for and in
parallel by `each`, so memory is bounded by the largest per thread. A
module depends on its own body and on its children's ports alone.

## Decisions

| # | Decision | Why |
| --- | --- | --- |
| I1 | One graph per module, for each distinct body, its generate blocks flattened into it. Hierarchy is kept | Instances whose parameters are equal share a body (S22), so OpenTitan's chip is 1,707 graphs. Flattening the design would give each instance its own. A generate block has no ports, so a node in one would reach out of it by name. |
| I2 | An interface is flattened: a port into one port per signal its modport lists, or per signal of the interface where it names none, `bus.valid`; an instance into the module holding it, its processes with it | A reader then knows one kind of connection. Of the modules PULP's benchmark designs build, fewer than one in a hundred have an interface port. |
| I3 | A word is two-state, with `undef` for a value the source does not define: an `x` it writes, a select out of range, a division by zero, a `case` that says nothing of a value its enum has no member for. What a two-state variable gives or is given is 0 there, as the source has it, but for what arithmetic makes of an `x` or of a zero divisor, which stays `undef`. A reader may take `undef` for any value, and not the same one twice. A signal never holds an `x`, so `a === 'x` is 0. A `z` is not lowered | This is what synthesis makes of the source. What `x` does in simulation is the source's behaviour, not its hardware's. |
| I4 | Registers and latches are inferred from what a process does, never from its keyword | A process is lowered once, and whether an `always_comb` holds state is what a rule asks of the result. |
| I5 | An asynchronous reset is a field of a register, a synchronous one is not | `if (!rst_ni) q <= '0; else q <= d;` on a clock alone is one circuit whether `rst_ni` is a reset or an enable that loads zero. The mux is kept, and what knows which signals are resets decides. |
| I6 | A `case` that covers every value of its selector makes no latch without a `default`, as `coverage` has it (S75), nor does a `unique` or `priority` one, or such an `if` without an `else`. What an enum has no member for is `undef` in the bits every item writes; in any other bit the variable holds, as the source has it | `case-incomplete` and the graph then agree, and so do they with synthesis. |
| I7 | A process that does not lower is one opaque node, whole, with why. What synthesis ignores, an `initial` or `final` procedure, an assertion, the initial value of bits that something writes, a `$display` or a delay in a process that lowers, is a simulation node, which is not opaque | A half-lowered process would be wrong without saying so. Of the benchmarks' processes only simulation is ignored, and a tool refuses the opaque alone. |
| I8 | Operations have no sign, and operands have the width they are used at | Every extension is a value of its own, so a reader needs no typing rules. It also means widths, signs and implicit conversions are gone: `x = sum` and `x = sum[7:0]` are one graph, and the rules that tell them apart read the typed body. |
| I9 | The bits of a signal are numbered as `Elaboration::reach` numbers them: a packed value's from its least significant, an unpacked array's from its left bound's element, an unpacked struct's from its first member | One word per signal, whatever its type, and one numbering for what a node writes and what `check` compares. |
| I10 | A crate of its own, over `astli-sema`'s public API | A reader of the hardware needs none of its internals, and a tool that builds on astli reads the same types astli does. |
| I11 | The graph is a simulator's input for the design, and holds nothing for one alone. What it needs beside it, `x`, delays, an event schedule and what is opaque here, it takes from the typed body ([`sim.md`](sim.md)) | The hardware is the same for both, and the graph is held to the source already. A testbench is statements, which the graph does not hold, so lowering an expression stays apart from lowering a process and depends on no node: a simulator's processes share it. |
| I12 | An opaque node or connection says what stopped it, the innermost construct that did and where: one no tool makes hardware of, a queue or a `fork`; one that this crate alone does not lower, a gate; or something that sema does not read or know, which it reports itself | The two are not one fault: the first is the design's to fix, and the second no judgement of it. Told apart where lowering stops, so `check` needs no list of its own of what is synthesizable, which could differ from what lowers. |
| I13 | A node names the process, assignment or gate that it is part of, and two things drive a variable, or a `uwire`, where the nodes or instances of two write one bit. An opaque node counts as any other, and an `initial` as none; a write that is not certain clashes with nothing. A signal of an interface is compared in the module that holds the instance, with what each module given it drives | The clash is of the hardware built, so every `if` on a parameter, loop and call is taken as it lowers, and `check` has no second reading of them. Two loops that end at other values share the bits both write, and an arm that a parameter turns off writes nothing. |
| I14 | A memory is a register that `Put`s write by row, not a kind of its own. A write to part of a row says which part, and no write is turned into an enable | What a reader makes of a memory, its ports, their number and what a read and a write of one row at once give, is a choice of its technology. The rows and the order of the writes are all of it that the source says. With an enable, each write's condition would be in the graph twice, and a byte enable written as the row read and changed would have to be recognised again. |
| I15 | A `Mux` has any number of arms, each with a condition of its own, and the first whose condition is 1 counts. A `case` is one with an arm for each item, a `unique` or `priority` `if` one with an arm for each of its conditions, and any other `if` and a `?:` one with a single arm | As a chain of two-way choices a `case` has lost that its items exclude each other: a synthesis tool has to find that again, and builds larger logic where it does not. A condition is a value like any other, `sel == 2'd1`, so a pattern, a range and a label that is no constant need no form of their own, and items that overlap keep their order. Whether two conditions exclude each other, their constants show, or a `unique` says it (I18). |
| I16 | An unpacked array that several `always` processes write at the same edge of one clock, all by nonblocking assignments, is one register. Where two write one row at once, the process written later counts | The standard leaves open which of the two counts, so this is one of the results the source allows, and the one Verilator gives. `undef` there would need the addresses compared for each pair of writes, for a case that a design with two ports most often rules out. With two clocks no register can be it, and an `always_ff` says that nothing else writes it. |
| I17 | Assignments that give the same bits of a `wire` or a `tri` one constant are one driver: the first is an `Assign`, and each other a simulation node that writes them. Any other second driver of a net is a node like the first | Equal drivers of such a net resolve to what they drive, so every reader would have to merge them, and most hardware IRs allow a bit one driver. Whether two values that are no constants are equal, the graph does not judge, and a net of another type resolves in a way of its own. The node that is left says where the source repeats itself, so nothing is dropped unsaid. |
| I18 | A `Mux` with several arms says whether it is `unique`: the source promises, by `unique` or `unique0`, that no two of its conditions are 1 at once. The first arm that holds still counts, so a reader may ignore it. One that relies on it takes any value where two are 1, and nothing more: it must not take it that they never are. `priority` promises that one holds, which I6 has | For `unique case (1'b1)` and conditions that are no constants, the source alone knows that they exclude each other, and a synthesis tool builds a smaller selection from it. The promise is not proved and may be wrong, where a simulation warns and takes the first arm, so hardware built from it can differ from the simulation: that is the reader's to choose. Within a branch that is not taken the conditions may overlap without breaking it, as the graph computes each arm whether or not it is taken, so it is a freedom in this one value and no fact about the signals. |
| I19 | The concurrent assertions of a module are a list of their own, `Modules::assertions`, lowered when asked, with values in an arena of their own. A sampled value function, `$past` and its kind, is a value of that arena that names a sample: what it samples, how many cycles back, its gate and its clock, and the value each variable it reads is declared with, which is its default sampled value and is marked as declared only. What is not read stands in the property as `Unsupported`, with why | A reader of `Module::values` must never meet a value that means a past cycle, and `Op` has no such variant, so nothing that reads the graph, `check`, synthesis or the simulator, pays for assertions or can mistake one. A property is checked over time where a node is a function of one cycle, so it is a tree of its own, and what the source says, a reset, a clock, the statements it runs, is kept where a checker looks for it. The declared value is what the standard gives a sample before the first cycle (16.5.1), and no hardware sets it, so no reader may take it for a reset. A form that is not read is said, with its place, and never dropped, as an opaque node says of a process (I7). |

## How the language lowers

An expression is a value for each operation, bottom up, its conversions
written out in the typed body already. `&&`, `||` and `!` are on one-bit
`Ne`-zero values; a reduction `&` is `Eq` to all ones, `|` is `Ne` to zero, `^` is
`Parity`; a select at a constant is `Extract`, at a value `Pick`. A name reads
the signal's bits, `Read`, and a constant select of one reads those alone.

- A sign is extended by a `Concat` that repeats it.
- A `Pick` counts rows, each as wide as an element, so an index is only taken
  from the end the range starts at, at a width where none it can hold wraps
  around into the word. A slice that can start below the first element selects
  from the word with `Undef` below it.
- What sema gives a value is a `Constant`: a parameter, a call of a constant
  function, `$clog2`. The arm of a `?:` that a constant rules out is not
  lowered, nor is the right of an `&&` whose left is 0, as either may select
  what the parameters leave out.
- `**` is a shift where its base is the constant 2. Any other is a product of
  a factor for each bit of the exponent, the base squared once more for each,
  or 1 where the bit is 0. So a constant exponent gives as many as it has ones.
- An `x` or a `z` in the pattern of `==?` or `inside` masks its bit. `===` with
  a constant that has one is 0 (I3).

A continuous assignment is an `Assign` node for each part its left side
names: a concatenation gives one per operand. A net's initialiser is one
too. One that gives a net the constant that another gives it drives nothing
(I17). A port connection is a `Link`: a value for an input, parts for an
output. Where an output is wider or narrower than what it drives, lowering
adds a signal between them, `u_core.count`. An input left out has its
declared default. One that nothing connects and that is a variable, `input
var`, holds what its type starts as, 0 in two-state bits; a net floats, and
has no `Connection`. An array of instances is one instance, whose links are as
wide as all its elements' ports together, the last element's in the lowest
bits: an input they share is repeated.

What a variable starts as is all that the bits of it ever hold that nothing
writes, not even an `initial`. If it is a constant, as a table's is, an
`Assign` drives them. A variable of an unpacked struct that has no initial
value of its own starts with those its type's members are declared with, and so
does a row read past an array's end.

A process is run symbolically: each variable it writes holds a value, and a
branch runs its arms from one state and joins each variable they differ in with
a `Mux`, a `case` all of its items at once (I15). A loop unrolls and a call
inlines. What a variable holds at the end is its data; the paths on which it is
not written are the enable's, but for a register written at an index. Bits
written on different paths are parts of their own, each with its enable:

| The process | Gives |
| --- | --- |
| waits for an edge | a `Reg` for each variable, with an enable where a path leaves it alone |
| waits for a second edge, whose level the outermost `if` tests | the same with a `reset`, its value that arm's |
| waits for no edge, and writes on every path | an `Assign` |
| waits for no edge, and leaves a path without a write | a `Latch` |

- A process that waits for no edge and reads a signal before it writes it
  reads the signal, as synthesis has it, so logic that feeds itself is a loop
  through the signal.
- An `automatic` variable of a block is `undef` until it is written, or 0 if
  it is two-state, or what a member of its type is declared with. One without the keyword keeps its value from run to run,
  so a process that reads it before writing it is opaque, but for one that
  only ever holds the constant it starts as.
- Which of two edges is the reset is found by trying: the process is run with
  the one signal at the level its edge leads to, then at the other, and
  neither run may read the other signal. What the first gives a register is
  its reset's value, on every path or the process is opaque: a constant where
  signals of the module that constants drive make it one, and else whatever
  the source reads. A register it does not write holds while the reset does.
- No flip-flop resets asynchronously to anything but a constant, so below a
  synthesized top `check` reports a reset to a value that is none. One that
  comes in through a port is one where every instance of the module gives the
  port the same, which `Modules::settle_resets` finds by lowering the modules
  that hold those instances, and theirs. A module's own graph does not say so
  (I1).
- A `break`, a `continue` or a `return` that only some paths reach is a
  branch: the other paths go on alone, and join those that left at the end
  of the loop, the iteration or the call. So a count holds a constant on the
  paths still in its loop, whatever the loop left on, and a loop is unrolled
  until a constant says that no path is left. One that ends on a signal,
  `i <= height`, has as many turns as the signal's bits allow, since 8 is past
  any three of them extended to the count's 32; what is computed from it,
  `height + 1`, has all 32, and never says so. A process that takes 65,536 iterations and
  calls is given up as endless.
- A call copies its arguments in, runs the body from its own typed body, with
  what the process has written so far, and copies out what it returns.
  Everything a function declares is made anew in each call, also where
  nothing says `automatic`, as synthesis has it. A function that calls itself
  is opaque, and so is one that writes an argument from within an
  expression, which may be evaluated on some paths alone.
- A target that an index picks is written whole, a `Put` of the new bits into
  what it holds: row `at`, from bit `low` on where only a byte or a member of
  it is written. A register holds the rest already. What waits for no edge has
  to have written it before, the whole or that member of every row: then the
  `Put` is into those alone, and what else drives another member, or that
  nothing does, is as it was.
- So a memory is one register, as wide as all its words, whose data is a chain
  of `Put`s, a later write around an earlier one (I14). A path that writes
  nothing gives the register's own value, and so there is no enable: `if (we)
  mem[a] <= x;` is `mux we (put mem at a*32 x) mem`.
- Several processes may write one memory, a port each (I16). They are run one
  after the other, in the order written, all of one turn of a generate loop
  before the next: each starts from the `Put`s of those before it, but reads
  what the memory held before all of them. The last has the register, and one
  that writes nothing else is a simulation node that uses nothing. Where they
  cannot share it, each would hold what the others write, and all are opaque.
- What stands in a process and only simulation runs, a `$display`, `$error`
  or `$finish`, an assertion that writes nothing, a delay on an assignment, is
  a simulation node beside those the process gives.

## Checked by simulation

`Printer` writes a module as plain Verilog, and Verilator simulates it
beside the original on the same random inputs; a difference is a bug in the
lowering. Printing is lossless but for `undef`, printed as `x`:

- One Verilog module per module. A definition built twice is `lane` and
  `lane_1`.
- Each signal is one vector of its bits, whatever its type (I9), under its
  own name, `\bus.valid `. Two names that differ only in how they are
  escaped are told apart by a number.
- Each value is a wire of its own width, so Verilog has no operand to extend
  and no sign to infer. Constants and reads are written where they are used.
- An index past its word is compared with the word's size and selects an
  `x`. The language gives one without that, but Verilator drops the upper
  bits of an index instead.
- A register or a latch is a `reg` of its own that is assigned to its part,
  as other bits of the signal may have another driver.
- What is opaque cannot be printed, nor an instance of an unknown module, nor
  a signal with no fixed size: each is an error that says what stopped it
  (I12), and the module is not written. A simulation node is left out, with a
  warning where it writes a signal, as `$readmemh` in an `initial` does, but
  for an assignment that only repeats another (I17).
- An `extern` module is not printed, as a library holds it. An instance of it
  has the name declared, not one for each set of parameters, and is given the
  parameters that are not at their defaults. One with an interface port, a
  port of an unpacked type or a type given is an error.

`elab --verilog` writes the same for a design, so that a tool that reads less
SystemVerilog than astli, as Yosys, is given one it can. It writes the modules
that print even where others do not, and fails.

The comparison builds each module that prints, with everything below it, with
the parameters it has in the design. Its ports are packed as I9 says and an
interface port gets an interface. Each one-bit input changes on its own, since
any may be a clock or a reset. Verilator has no `x`, so the model runs with
24 choices of what each `x` and each register's first value is, and an output
bit that is not the same in all of them is not compared. One that differs
from the source is run with up to 384 choices before it counts, as it may
depend on an `x` that seldom shows. A bit that the source itself gives
differently in runs whose registers start alike follows an `x` of its own,
and is not compared either.

It leaves out a module with a port that goes both ways or is an unpacked
struct, and it can report a difference that is none where a variable's
initial value, which the graph ignores where something writes it, matters only
in a rare state.
Outputs are read later than any delay on an assignment ends, as the graph
ignores that too, and assertions are off, as random inputs break them.

## Clocks and resets

`Clocks` says of each register and latch the tops build where its clock and
its asynchronous reset begin. It holds every module and the tree of
instances, and walks back from the register: through the values of a module,
up from an input to what the instance is given, and down from an instance's
output into it.

```systemverilog
assign clk_o = clk_i & en_q;      // u_gate, en_q a latch open while clk_i is low
always_ff @(posedge gated) ...    // clock: posedge clk_i, through logic and state
```

A walk is short, since little stands between a pin and a clock, and the
registers of an instance share one for each clock and reset they read. So
each is made when asked for, and the 811,200 registers of a manycore take
0.2 s on four cores.

What is followed are bits, so a clock beside data in one struct is a clock,
and the data is not.

| # | Decision | Why |
| --- | --- | --- |
| C1 | A clock is a set of origins: inputs of the top, and signals no hardware drives, as a testbench's clock. Each has the edge that acts and whether logic, a mux or a register stands between | Which operand of `clk & en` is the clock, nothing says. Both are origins, and a reader sees that a gate joins them. |
| C2 | A register on a clock's way is followed to its own clock, and a latch to its enable, never to their data | A divider's output changes when its clock does. So does a clock gate's enable, which then adds no origin of its own to the clock it gates. |
| C3 | The select of a mux is an origin marked as only selecting. Where an arm is a constant it counts in full | A clock mux is switched while nothing depends on it, but `en ? clk : 0` is a gate. |
| C4 | A register on a reset's way is an origin, and its own reset another | A synchronizer's output is asserted by the pin and released by the register, and whether two resets are released together is what a reset crossing asks. |
| C5 | What is not lowered is an origin, marked as opaque, and what it reads is not followed. What only may drive a signal, as an instance of an unknown module may, counts where nothing else drives it | A PLL's two outputs both follow its reference, and are not one clock. The model of OpenTitan's analog block makes every clock of the chip and reads signals of most of it, so a walk through it takes in the chip and says no more. |

A rule asks the other way around, which signals of a module are clocks and
resets. `Clocks::clock_nets` and `reset_nets` give the bits that carry one,
and what makes one rather than carrying it on: an operation, or a register.
They follow the same ways as far as only copies and inverters stand on them.

| # | Decision | Why |
| --- | --- | --- |
| C6 | A net ends where anything but a copy or an inverter makes it, an opaque node among them | Behind `rst_ni & ~clear_i` stands a signal that is no reset, and nothing says which. |
| C7 | A reset is also followed from an instance to the inputs given it, though nothing there takes it as an asynchronous one | A module that reads its reset as data, or resets at the clock's edge alone, is where a rule looks. A clock needs no such step, as what makes one stands on its way to a register. |
| C8 | A module's nets are those of any of its instances, with the first instance named | A rule reports a place in the source once, and a cell that gets a reset in one place gets data in another. |

A synchronous reset has no field (I5). A rule takes a register to have one
where a mux on a reset net gives it a constant, so it finds only one by a
signal that resets another register asynchronously.

## Crossings

`Clocks::crossings` gives the registers whose data a register of another
clock takes without two flops in a row, and those that reset one there. The
cone of a register's data may be most of a design and few registers cross,
so it is asked in two steps. One pass forward marks each signal, as a whole,
with the clocks whose registers reach it through logic alone. Only a
register that another clock's mark reaches is then walked back from, bit by
bit, and only along signals so marked. The marks take in every way the walk
may go, so nothing is missed: walking back from every register finds the
same on the benchmarks.

| # | Decision | Why |
| --- | --- | --- |
| C9 | Two clocks are one where they begin at the same origins, or at signals the project gives one name, and are asynchronous otherwise. A project names a clock by the signals that carry it, and following a clock ends at them | A divided or gated clock begins where its source does. What else is synchronous, the design does not say. A clock behind a scan mux begins at two pins until its name stands after the mux. |
| C10 | A register is a synchronizer's first flop if it takes one bit of another clock's, in one bit of its own, and one register of its clock takes that, unchanged or gated, and nothing else reads it. Every other crossing is unsafe, unless the project names the module or the signal | A gate is what a synchronous reset is. Whether a handshake or a Gray code is right, no path between two registers shows, and taking an enable from the right clock as proof of one would hide the mistakes. |
| C11 | A crossing is one register and one clock that takes its data, with the first register that does and how many do. A register that takes data from several is counted once, for the first | On OpenTitan, its clocks and cells named, that is 40 where 264 registers take them. What is wrong is how the data leaves, and it is fixed or named there. |
| C12 | Data from an input of a top, or through what is not lowered, is of no known clock and crosses nothing. A latch that an `always_comb` infers has no clock | Neither says a clock, and to assume one would report every input. |
| C13 | A register that resets one of another clock asynchronously is a crossing of its own, but for a synchronizer's: a flop that copies one of its own clock and reset, or whose one other bit a next flop takes as C10 has it | The release of a reset is timed by the clock it comes from. In a synchronizer the first flop settles before the second takes it, whatever it is given, so that it takes a constant need not be known. |

## What reads it

- `check --top` lowers every module it builds. Below a top marked
  `synthesis = true` each opaque node or connection is an error, one for each
  place in the source that stopped it (I12), and so is a variable that
  hardware reads bits of which only an initial value sets; below any other it
  is silent ([D25](plan.md#4-decisions)). In all of it, two drivers of a variable or a
  `uwire` that may have one are an error (I13).
- Rules that ask what the code builds: a latch, an asynchronous reset, a
  register's keyword. Rules on widths, signs, selects and `case` read the
  typed body, and the rest the source.
- `inferred-latch`, from each `Latch` that an `always_comb` or an `always @*`
  gives and that hardware reads. One that nothing reads is a temporary: a
  read after the write takes the value written, not the signal.
- `incomplete-sensitivity`, from what the nodes of a process without a clock
  read. The graph follows all of it and keeps nothing of the list, which the
  rule reads from the source.
- `read-before-write`, from what the nodes of an `always_comb` read of the
  bits that it assigns on every path: a read after the write takes the value
  written, not the signal.
- `bit-counting-function`, from where the values of a module below a top
  marked `synthesis = true` are written: a `$onehot` is additions in the graph,
  and the source says what they were.
- `clock-crossing`, from `Clocks::crossings`.
- A tool that checks properties reads `Modules::assertions`: for each
  assertion its kind, label, place among the generate blocks, clock, `disable
  iff` (the module's `default disable iff` where it writes none), the property
  as a tree, and the statements it runs, which are found in the typed body of
  its scope (`Names::typed`). What a `bind` adds is a module of its own, whose
  instance says it is bound: its assertions are that module's list.
- `elab --stats`, from `Module::state`: the bits of each `Reg` and `Latch` that
  reach an output, an instance or an opaque node. Without that, CVA6 would have
  173,370 flip-flops rather than 34,719, most of them copies of its caches'
  tags that only assertions read.
- `diff`, from `astli_ir::diff`: see [below](#two-versions).
- `reset-in-logic`, `reset-kind` and `forbid-derived-clock`, from
  `Clocks`' nets. Of what an opaque node does with a clock or a reset they say
  nothing.

## Two versions

`diff` compares two modules that stand in the same place of two designs, signal
by signal:

- **A signal that both have by name** is compared itself, and stands for itself
  where it is read. So a change is told where it is made, and not at each
  signal that it feeds. If two values still differ, they are compared once more
  with such signals looked through, since one version may read a signal where
  the other has what drives it.
- **A signal that only one has** is looked through, to what drives it. How logic
  is cut into signals is then no difference.
- **A register that only one has** is paired with one of the other version: the
  one that the same output copies, the only one of its name in another block or
  instance, or the only one that does the same. Left over, it is added or
  removed. A register with an enable is compared by its next value, as one that
  keeps its value through a mux.
- **An instance that only one has** is replaced by its hardware if that is logic
  alone, or if registers or instances that the other version has and this one
  lacks are in it by name: the module became a wrapper. Otherwise it is added or
  removed.

Two values over the same signals are the same if they are the same operations,
the operands of those that commute in one order. If they are not, they are
computed for random inputs, and all of them where there are at most 12 bits. An
input with two results is a change. Without one, the two are the same if all
were tried, and otherwise `Rewritten`, which is no proof. A bit that is not
defined in one of them is no change, but proves nothing either.

What no hardware reads is left out. What the graph leaves opaque is compared by
its text, so a parameter that changed in it goes unnoticed.

**Why not** compare the text of the two graphs: in an update of Ibex it
calls 24 of 33 modules different and cannot say where, as each new wire and
each new wrapper is a difference.

## How it is held

`tests/data/ir` holds the graph of each case and its Verilog, or why there is
none. The `verilator_` tests simulate each case that prints, graphs made by
hand with every operation, register and latch, and the modules of nine of the
benchmark designs that print, but for the largest, which take Verilator
gigabytes and whose parts are compared by themselves. The `Fuzz` workflow
simulates about 10,000 random modules every night, which
`astli_testing::random` makes: small ones, whose operands have other widths
and signs than what they are used with. They leave out what simulators may
disagree on, an index out of range or a division by zero, and what Verilator
is known to take wrong. `tests/data/clocks`
holds where the clock and the reset of each register of a case begin, and the
lint cases of the rules above hold their nets and crossings. `tests/data/diff`
holds what differs between two versions. Random modules are the same as the
Verilog that they print as, and what `diff` calls the same after a random fault
was put into it, Verilator finds the same. The `corpus_benchmarks` tests
count the opaque nodes of each benchmark variant in the `ir.txt` beside its
`check.txt`, a count that only falls: a change that raises one says why.

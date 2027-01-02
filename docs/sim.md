# The simulator

> **Status:** a design runs through Cranelift or C, whatever its clocks are,
> with its inputs set by a program that calls it or, through Cranelift, by a
> testbench; the rest is designed (M23 in [`plan.md`](plan.md#5-milestones)). `build`, `run` and `test` take it with
> `--sim astli`, as a preview (V1), and no release waits for it.

A simulator of astli's own, for the loop of editing, building and running a
test. It takes the design from the word IR ([`ir.md`](ir.md)) and compiles it
to machine code in memory, so that a run starts in well under a second, where
Verilator and a C++ compiler take many. A slower build in C gives the speed
for a long run. `build`, `run` and `test` drive Verilator unless told otherwise
([`build.md`](build.md)), and Verilator is what this one is held to.

```text
word IR ────▶ one graph of the design ──▶ passes ──▶ plan ──▶ Cranelift, or C
              flattened                              order and groups
typed body ─▶ testbench processes
```

## Decisions

| # | Decision | Why |
| --- | --- | --- |
| V1 | A preview until it earns more (C15). It is a crate of its own, `astli-sim`, published since the driver depends on it, with a version of its own and no API promised, as `astli-lsp` (D18). Verilator stays the default | A preview changes as it has to, without holding back a release or breaking a command, and is how others find out what is missing. |
| V2 | Two-state. What a register holds before anything gives it a value, and what the source does not define, as a row past the end of an array, is drawn from a seed. A division by zero is 0, as in Verilator. Four-state may come later as a pass that gives each value a second word, and until then `undef` stays in the graph up to the last step, a register's place in the state can hold a second word, and what a testbench reads has a type that can hold unknown bits | A design without the pass is the same code as if there were none, so 0 and 1 pay nothing for it. As a plain rewrite of the graph four-state was 6 to 11 times slower, so it is no default. |
| V3 | The design comes from the word IR, and a testbench's processes from the typed body. A design that reads what an opaque node drives is refused, with why | Registers, latches, memories, widths and signs are settled there, and held to the source by simulation; a second lowering would be a second place for the same faults. Delays, events, `fork` and classes never lower, and a simulator reads them as statements. |
| V4 | Cycle-based: the operations of a clock are sorted once, cut into groups, and a group runs only when a value it reads has changed | In a cycle of CVA6 13.5% of the operations have a changed input, in CV32E40P 23.7%. An order found once needs no event queue. Where most of a design is busy, as in a small core, everything is computed instead. |
| V5 | The simulator has a graph of its own, of the whole design, and its passes work on that | The word IR is one fixed form, with nothing optimised (D23), since `check`, `lint` and synthesis read it. A code generator can do little of this: it does not know that nothing reads an output, that two modules are copies, or that a group is idle. |
| V6 | One plan, two outputs with the same layout of the state: Cranelift by default, and C for `--release` | CVA6 starts after 0.5 s through Cranelift and runs at 130 kHz, at 197 once it has recorded itself (V7), and through C at 305, where Verilator runs at 226. C rather than Rust, which compiles as fast, because more machines have a C compiler, and a C++ testbench links with it. |
| V7 | A stretch of a run may record which values change, and the groups are cut by it (profile-guided optimization). It decides what is grouped, never what is computed, and one setting turns it off for both outputs. A run through Cranelift does it on its own once it turns out to be long, and goes on from the same cycle | It takes CVA6 from 130 to 197 kHz through Cranelift and from 193 to 305 through C, and CV32E40P from 660 to 936 and from 1,100 to 2,962, the largest gain of any pass. What is recorded has to be like what follows, and nothing is more so than the run itself. |
| V8 | Instances of one module share its code, with a pointer to their state, where that saves much of it | With four busy CVA6 a copy each no longer fits the second-level cache: 12 kHz through Cranelift, against 35 shared, and 58 against 81 through C. Large designs are mostly copies: Occamy's 27.5 million values are 410,000 different ones. Where little is saved, sharing costs up to a tenth of the speed, as nothing can be folded or cut across it. |
| V9 | Parallel in this order: runs beside each other, a thread for each large part that meets the others once a cycle, and vector lanes for many small busy copies. No GPU | A cycle of CVA6 is about 3 µs, too little to split between threads. 16 CV32E40P in vector lanes run 2.9 times as fast in total as one alone, and CVA6 slower than when it skips. The one published comparison on an Apple GPU, of gate netlists, has Verilator ahead on every design. |
| V10 | A recording holds the inputs, and each register and memory row that changes. Every other signal is computed from it when somebody asks. The questions, a signal's value over a range or the first cycle a condition holds, are a command's output before they are a waveform file | What changed is known at the clock edge already, so recording cost 5% where Verilator's waveforms cost a factor of four. A test's reader, a person or an agent, mostly has one question. |
| V11 | Held to Verilator: the outputs of a module agree in every cycle of random input, on the designs that hold the word IR. The aim for speed is Verilator's, on long runs too | A simulator that is quick and wrong is worse than none. |
| V12 | One clock is a special case, found, and any other design looks at its clocks for edges, as often as one changes another | It costs the special case nothing: which registers an edge loads is computed with the rest, once a cycle. The general one gives what a simulator with an event queue does, without the queue. A clock that nothing else reads has nothing computed again where it changes, which is worth a quarter of the speed on serial_link. |
| V13 | A testbench is what the word IR has no hardware for, and it is interpreted: its typed body is translated once to a list of steps, which has all four states | In a block's test the building is what takes long, and the list is there in a few milliseconds. It is also what a compiler would start from, which follows if a testbench takes more than a tenth of a long run. The values and operators are those sema evaluates constants with, so that an operator means the same in a parameter and in a test. |
| V14 | What can't be run is an error before the run starts, at its place in the source. Assertions of more than one point in time, and checkers that a `bind` adds, are the exception: they are left out and counted | A test that quietly does less than it says is worth nothing. But many modules hold such assertions, and a test without them still checks its own results. |
| V15 | In a testbench's run what the source does not define is 0, unless a seed is asked for (V2) | Testbenches are mostly written for four states, where an `if` on an `x` is not taken and a reset that falls from an `x` is an edge. From 0 such a test does what it does there, and with a random start some never begin. |
| V16 | The long-term release of Cranelift, which gets fixes for two years, rather than the newest | It runs the designs as fast, and asks for a Rust three releases older, which building astli from its source then asks for too. |
| V17 | `mailbox` and `semaphore` are classes written in SystemVerilog, in a package `std` of 75 lines that is read beside the design. An object's place is taken by another once no handle refers to it, which is looked for every 1,000 new objects; objects that refer to each other stay until the run ends | They need nothing that other classes lack, and sema finds them as it finds any class. A count of each object's handles is all that is kept for it. A ring of handles is rare in a block's test, and a run is short. |
| V18 | `randomize` has no solver. A variable is drawn from the ranges and the list of choices that its constraints leave it, as `inside`, `dist` and comparisons with known values do, and all are drawn again until every constraint holds, 10,000 times at most; then the run ends and says so | The testbenches looked at need no more, and a solver is a large dependency. Verilator needs one installed even for a range. A `randomize` that returned 0 there would say that the constraints contradict each other, which is not known. |
| V19 | A fault for a testbench to notice (B23) is put into the word IR, at every value that comes from one place of the source, and the changed design is compiled again. One run of the testbench with the design as it is tells which faults make a difference in it: beside each value the design computes what each fault would make of it, and one bit says whether the two ever differed | A fault is one in the source, where one may be told of it, and there it is once for all instances and turns of a loop. The design is read once and compiled again in milliseconds. A fault that never makes a difference needs no run, as it would be the same one, and it says more: no stimulus reaches that logic. Tried on 18 testbenches of `common_cells`, a run of each such fault took the same steps. |

Testbench support grows as tests need it. UVM and a constraint solver are not
planned.

## What is built

`astli-sim` makes a design run, in four steps:

1. **One graph of the design.** Its outputs are followed back through the
   modules, and the next value of each register met is followed in turn, so
   logic that nothing reads is never met. Equal operations on equal operands
   are one value, and what a parent ties off is folded. Where logic feeds
   itself it is cut, and computed again until it settles. A bus whose bits only
   depend on other bits of it is no such loop: once one is met, the values on
   it are asked for by the bits needed.
2. **An order, in parts.** Each value is made after its operands, so the order
   they are made in is one to compute them in. It is cut into parts of at most
   64 values, where the fewest words pass from one part to another. A part
   stores what others read, and only where that changes sets the flag of each
   part that reads it; one whose flag is not set is not run. A register too
   loads only if what an edge reads for it has changed. In a cycle of CVA6 a
   third of its parts run.
3. **Steps**, for the values of a part. What only one side of a choice needs is
   computed only where that side is taken, if it is worth a branch.
4. **Code**, written once for both outputs as operations on words of 64 bits. A
   wider value is a pointer to its words, so that a choice between two memories
   copies neither. A register wider than 64 bits is written where it is, only
   the rows that change. Cranelift compiles 1,024 values to a function, with
   its own optimizer off: the graph is folded already, so it takes a fifth
   longer to start and gains nothing. The C is compiled by `cc`, or what `CC`
   names, a file for each function, and loaded as a library.

Where a module is there more than once and a copy each would be 20,000 values
more, it is a **unit**: a graph, an order and code of its own, compiled once.
Each instance has memory of its own within its parent's, and the code is given
where that begins. A parent gives an instance its inputs as values it makes,
and reads its outputs where the instance keeps them, each with the flags of
what it changes. An input that is the same constant for all instances is
folded.

An instance is not computed in one go, since an output may depend on an input
that another output of it feeds. The outputs that need the same inputs are
made together, each such class once what it needs is there, and all that an
instance can do at once it does at once. That is known from the module alone,
so two units can seem to feed each other where their values do not. One of them
is then computed before what it reads, and once more if that changes. What one
instance's register clocks or resets in another works as within one graph. Only
a module whose clock is gated by what changes with the clock itself is no unit.

Code that **records** looks in 512 cycles, spread over the run, which values
change. The parts are cut anew by that, up to 800 values each, where a cycle
takes the least: a flag that is hard to guess costs more than a little work, so
a part that is mostly busy always runs. If the whole design is busy enough all
of it does, as one function. CV32E40P is, and CVA6 is not.

A run through Cranelift does that by itself. Once it has gone on for five times
as long as its code took to compile, it goes on with code that records, for a
fifth of that time, and then with code that is cut by it. Both are compiled on
a thread beside it. The new code takes over, between two cycles, what the
registers, the memories and the inputs hold, what the clocks were and what was
drawn for what is not defined, and computes the rest again. CoreMark on CVA6,
which takes 4 s, is as fast with it as without, and what runs for longer gains.

For the C whoever runs the design says when to record. A short stretch will do,
if it does what the design does later. CVA6 is as fast after 50,000 cycles of
CoreMark as after all 563,281. With random inputs recorded instead it runs at
172 kHz, and with only the loading of the program at 138, both slower than with
no recording.

Where every register loads at the rising edge of one input, that clock is no
value of the graph. Everything is computed while it is low, and a register is
asked what its own clock is with the design's low and high: where it rises, the
register loads. A gate made of a latch needs no rule of its own then.

In any other design, one with a second clock, a falling edge, a clock that a
register makes or another kind of latch, no clock is special (V12). Each is a
value, and after everything is computed it is compared with what it was. The
registers of each that rose load, all at once, and as one of them may be a
clock too, this is done again until none rises. A latch is a register that
takes on what the latch gives out each time, and is what it gives out while it
is closed. Which of the two a design needs is found, not asked for.

Two things are not as in the source. The word IR does not keep that a register
is written by a blocking assignment, as some clock dividers are so that their
clock rises before the other registers change: here it rises after. And a
register that reads its own clock as data gets the level from before the edge
where there is one clock, and from after it otherwise.

An asynchronous reset to what is no constant and an `inout` port are refused,
and so is a process that is not lowered and may write a signal of another
module. One that only looks into other modules, as those that print a trace do,
is left out.

Its tests hold every operation to the constant the word IR folds it to, whole
modules to Verilator, which reads them as `elab --verilog` prints them, the C
to what Cranelift's code gives from the same start, and what small testbenches
print to what they print in Verilator.
`cargo run --release -p astli-sim --example simulate` runs a filelist, and
`scripts/sim-bench.py` measures it beside Verilator.

### Testbenches

A testbench's processes are the nodes that the word IR is opaque for or that
only simulation runs: each `initial`, what has a delay or prints, and a
continuous assignment that does not lower. Nobody marks them, and what lowers
beside them in the same module is compiled like the rest.

A process is its variables and its place in the list of steps. To wait is to
stop there, a `fork` starts another, and a task is a list that is called, so
none needs a thread. It may print, draw random numbers, use queues,
associative arrays, strings and unpacked structs, and read or write a signal of
an instance below its module by name, or of an interface through a `virtual`
one.

An object is its variables and the class it was made as. Each specialization of
a class has its own methods, translated when something makes an object of it or
calls it, and a `virtual` method is looked up in the object's class when it is
called. `randomize` is such a method, which each class gets from its `rand`
variables and its constraints (V18). So what a constraint can't be run for is
an error once an object is randomized, not before the run (V14): which classes
are, only the run says.

It reads the images of memories, `$readmemh`, and the run's plusargs,
`$value$plusargs`, but no other file.

The design gets an output for each signal a process reads, and an input, or the
register itself, for each it writes. An `x` is a 0 there. At one point in time:

1. The processes that are ready run until each waits. What they write with `=`
   the others see at once.
2. The design is computed, as far as something changed, up to where it knows
   which clocks have an edge.
3. The processes that wait for an edge or a change run. They still read what
   the registers held before.
4. The registers load, and what was written with `<=` is taken on.
5. Again from 1, until nothing changes. Then `$strobe` prints, and time goes on
   to where the next process waits.

Which of two processes that wait for one signal runs first is open in the
standard, and here it is the one that began to wait first.

### Faults

`Testbench::faults` lists the faults that the source has places for: an operator
swapped for a near one, a `!` or `~` left out, a condition of an `if` or `?:`
that never or always holds, a label of a `case` that never matches. One that
would turn a condition around is left out, as it is noticed wherever one of the
two is that fix the condition. So is a `-` for a `+` where the design uses one
bit of it, as that bit is the same.

`Testbench::watching` finds which of them make a difference in a run (V19), and
`Fault::put_in` gives the design with one of them. What the testbench
interprets has no faults: an `always_ff` that also prints is one of its
processes.

## Measured

One thread of a four-core cloud machine, the best of three runs of
`scripts/sim-bench.py`: CoreMark on the two cores, and writes that serial_link
sends to itself over its pins. Verilator is 5.054. All take the same number of
cycles and end with the same checksum.

| | Compiled by | CVA6 | CV32E40P | serial_link |
| --- | --- | --- | --- | --- |
| Cranelift, no PGO | | 130 kHz | 660 kHz | 4,410 kHz |
| Cranelift | | 197 kHz | 936 kHz | 5,859 kHz |
| C | clang 18 | 305 kHz | 2,561 kHz | 9,149 kHz |
| C | GCC 13 | 247 kHz | 2,962 kHz | 7,745 kHz |
| Verilator | clang 18 | 226 kHz | 2,981 kHz | 8,140 kHz |
| Verilator | GCC 13 | 191 kHz | 2,658 kHz | 7,550 kHz |

So through C CVA6 is a third faster than with Verilator, serial_link a tenth,
and CV32E40P level with it, if each is given the compiler that suits it.
Cranelift's speed is that of the third run in a row, when it has recorded and
compiled again. From source, each is ready after:

| | Compiled by | CVA6 | CV32E40P | serial_link |
| --- | --- | --- | --- | --- |
| Cranelift | | 0.5 s | 0.07 s | 0.02 s |
| C | clang 18 | 8.0 s | 1.4 s | 0.4 s |
| Verilator | clang 18 | 13.3 s | 4.6 s | 4.4 s |

C's includes the run that is recorded, here the first 50,000 cycles. The
program measured is the one recorded, so another may gain less.

What sharing code is worth shows where a module is there often. Four CVA6 run
CoreMark beside each other, the others random inputs:

| | Ready, a copy each | Ready, shared | Speed, a copy each | Speed, shared |
| --- | --- | --- | --- | --- |
| Four CVA6, Cranelift | 1.7 s | 0.5 s | 12 kHz | 35 kHz |
| Four CVA6, C (clang 18) | 18 s to compile | 5 s to compile | 58 kHz | 81 kHz |
| Ara, Cranelift | 2.7 s | 1.6 s | 16 kHz | 54 kHz |
| RedMulE, Cranelift | 7.5 s | 1.3 s | 0.7 kHz | 5.2 kHz |
| Snitch cluster, Cranelift | 6.3 s | 1.3 s | 1.5 kHz | 11.6 kHz |

Here Cranelift's code is as it is before it has recorded: after that, it runs
the four CVA6 at 50 kHz, and Verilator at 53. Code grows with the different
modules, not with their instances: the 48 Snitch clusters of Occamy are ready
after 1.7 s, and run at 0.2 kHz on one thread.

Of the 27 testbenches of `common_cells` 24 run to their end, two of which
`check` stops in `astli run`, for a mistake in their source that Verilator
rejects too. Of the other three one needs a clocking block, one a `let`, and
one has parameters by default that it can't run with. Each is ready after
0.03 s at most, where Verilator takes 5 to 6 s to build one on four cores.
Verilator runs 12 of them to their end too, and 11 have the same result in
both. In the tenth, for
`cc_clk_mux_glitch_free`, a reset that begins at 0 is no edge in Verilator and
falls from an `x` here, after which the testbench reports one error. Most run
for less than 0.2 s, the longest for 13 s, and `cc_cb_filter`'s for three
minutes, for its 10 million cycles.

## Steps

What is built is above. What follows, in this order:

1. The recording and its questions.
2. Threads for clusters, then vector lanes.
3. Four-state values.

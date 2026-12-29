# The simulator

> **Status:** a design with one clock runs through Cranelift, from random
> inputs; the rest is designed (M23 in
> [`plan.md`](plan.md#5-milestones)). It is an experiment: no command and no
> published crate depends on it, and no release waits for it (V1).

A simulator of astli's own, for the loop of editing, building and running a
test. It takes the design from the word IR ([`ir.md`](ir.md)) and compiles it
to machine code in memory, so that a run starts in well under a second, where
Verilator and a C++ compiler take many. A slower build in C gives the speed
for a long run. `build`, `run` and `test` go on driving other simulators
([`build.md`](build.md)), and Verilator is what this one is held to.

```text
word IR ────▶ one graph of the design ──▶ passes ──▶ plan ──▶ Cranelift, or C
              flattened                              order and groups
typed body ─▶ testbench processes
```

## Decisions

| # | Decision | Why |
| --- | --- | --- |
| V1 | An experiment until it earns a place. It is a crate of its own, `astli-sim`, unpublished and run by its tests and an example; no command names it. The first command that does marks it a preview (C15) and publishes the crate, which promises no API, as `astli-lsp` does (D18) | Nothing of it can then hold back a release, change a version or show in the changelog. A published `astli-cli` cannot depend on an unpublished crate, not even under a feature, so the two go together. |
| V2 | Two-state. What a register holds before anything gives it a value, and what the source does not define, as a row past the end of an array, is drawn from a seed. A division by zero is 0, as in Verilator. Four-state may come later as a pass that gives each value a second word, and until then `undef` stays in the graph up to the last step, a register's place in the state can hold a second word, and what a testbench reads has a type that can hold unknown bits | A design without the pass is the same code as if there were none, so 0 and 1 pay nothing for it. As a plain rewrite of the graph four-state was 6 to 11 times slower, so it is no default. |
| V3 | The design comes from the word IR, and a testbench's processes from the typed body. A design that reads what an opaque node drives is refused, with why | Registers, latches, memories, widths and signs are settled there, and held to the source by simulation; a second lowering would be a second place for the same faults. Delays, events, `fork` and classes never lower, and a simulator reads them as statements. |
| V4 | Cycle-based: the operations of a clock are sorted once, cut into groups, and a group runs only when a value it reads has changed | In a cycle of CVA6 13.5% of the operations have a changed input, in CV32E40P 23.7%. An order found once needs no event queue. Where most of a design is busy, as in a small core, everything is computed instead. |
| V5 | The simulator has a graph of its own, of the whole design, and its passes work on that | The word IR is one fixed form, with nothing optimised (D23), since `check`, `lint` and synthesis read it. A code generator can do little of this: it does not know that nothing reads an output, that two modules are copies, or that a group is idle. |
| V6 | One plan, two outputs with the same layout of the state: Cranelift by default, and C for `--release` | CVA6 starts after 0.5 s through Cranelift, and runs at 304 kHz after 14.5 s through C, where Verilator takes 17 s and runs at 225. C rather than Rust, which compiles as fast, because more machines have a C compiler, and a C++ testbench links with it. |
| V7 | A short run at the start may record which values change, and the groups are cut by it. It decides what is grouped, never what is computed | It took CVA6 from 185 to 276 kHz, the largest gain of any pass. |
| V8 | Instances of one module share its code, with a pointer to their state | With four busy CVA6 a copy each no longer fits the second-level cache: 13 kHz, against 48 shared. Large designs are mostly copies: Occamy's 27.5 million values are 410,000 different ones. |
| V9 | Parallel in this order: runs beside each other, a thread for each large part that meets the others once a cycle, and vector lanes for many small busy copies. No GPU | A cycle of CVA6 is about 3 µs, too little to split between threads. 16 CV32E40P in vector lanes run 2.9 times as fast in total as one alone, and CVA6 slower than when it skips. The one published comparison on an Apple GPU, of gate netlists, has Verilator ahead on every design. |
| V10 | A recording holds the inputs, and each register and memory row that changes. Every other signal is computed from it when somebody asks. The questions, a signal's value over a range or the first cycle a condition holds, are a command's output before they are a waveform file | What changed is known at the clock edge already, so recording cost 5% where Verilator's waveforms cost a factor of four. A test's reader, a person or an agent, mostly has one question. |
| V11 | Held to Verilator: the outputs of a module agree in every cycle of random input, on the designs that hold the word IR. The aim for speed is Verilator's, on long runs too | A simulator that is quick and wrong is worse than none. |

Testbench support grows as tests need it: processes that wait, delays, tasks,
`fork`, queues, simple classes and `$display` first; UVM and a constraint
solver are not planned.

## What is built

`astli-sim` makes a design with one clock run, in three steps:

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
3. **Machine code**, 1,024 values to a function. Cranelift's own optimizer is
   off: the graph is folded already, so it takes a fifth longer to start and
   gains nothing. A value of at most 64 bits is a machine word, and a wider one
   a pointer to its words, so that a choice between two memories copies
   neither. A register wider than 64 bits is written where it is, only the
   rows that change.

The clock is no value of that graph. Everything is computed while it is low,
and a register is asked what its own clock is with the design's low and high:
where it rises, the register loads. A gate made of a latch needs no rule of its
own then. Two clocks, a falling edge, any other latch, an asynchronous reset to
what is no constant and an `inout` port are refused.

Its tests hold every operation to the constant the word IR folds it to, and
whole modules to Verilator, which reads them as `elab --verilog` prints them.
`cargo run --release -p astli-sim --example simulate` runs a filelist.

## Measured

From a throwaway prototype, with CoreMark on one thread of a four-core cloud
machine, best of five. Each run gave the same number of cycles and the same
checksum as Verilator 5.054, whose C++ was compiled with `clang -O3`.

| | Ready after | CVA6 | CV32E40P |
| --- | --- | --- | --- |
| Cranelift | 0.5 s | 111 kHz | 848 kHz |
| Cranelift, groups by a stored profile (V7) | 0.5 s | 160 kHz | |
| C | 14.5 s | 304 kHz | 2,748 kHz |
| Verilator | 17 s | 225 kHz | 2,947 kHz |

"Ready after" is for CVA6, from source, and C's includes the 3 s of recording
its profile. The profile is from the start of the program measured, so another
program may gain less. The prototype has one clock and no testbench.

## Steps

1. A design with one clock and no testbench, through Cranelift, its inputs
   random.
2. C with the profile. CVA6 beats Verilator in a benchmark that stays.
3. Several clocks, latches and starting values. serial_link agrees with
   Verilator.
4. Instances share code.
5. Testbench processes, and with them `--sim astli` as a preview (V1).
6. The recording and its questions.
7. Threads for clusters, then vector lanes.
8. Four-state values.

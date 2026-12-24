# Design principles

What a change to astli is held to, before its tests are. What was decided,
and why, is in [`plan.md`](plan.md#4-decisions); how work lands is under
Conventions in [`CLAUDE.md`](../CLAUDE.md#conventions).

## The simplest correct design

- **Look for the simpler design before writing the first one you have.** Of
  two that answer what is asked, the one with fewer passes, types and lines
  wins. Clocks and resets were first followed by summing up every module,
  2,600 lines that also found where a register's data comes from, which
  nothing read ([#952](https://github.com/fischeti/astli/pull/952)). Walking
  back from each register took 900
  ([#957](https://github.com/fischeti/astli/pull/957)).
- **If you keep the larger one, the pull request says why:** the input the
  simpler one gets wrong or is too slow on, tried rather than supposed.
- **Build for a reader that exists.** What a later step might need goes in
  that step's issue, with a link to any code that already does it. It is not
  merged ahead of the step.
- **Change what is there rather than patch around it.** When a feature or a
  rule fits only as a special case, redesign what it does not fit, or remove
  the rule. A break is no reason not to.
- **A cleanup leaves less to understand.** Removing dead code is the least of
  it: look for two mechanisms that can be one, a type or a pass that need not
  exist, a structure that makes a case impossible.

## Sound before fast

- **A sounder implementation is worth a slower `check`.** Measure the cost
  and state it in the pull request, but do not keep the less sound one for
  it. `check` and the lint rules moved onto the typed body at 2 to 21% more
  instructions ([#948](https://github.com/fischeti/astli/pull/948)).
- **An optimisation has to pay on ordinary code.** Measure it over the
  benchmark designs. A gain on one design, for how that design happens to be
  written, does not carry the code it adds.

## One place to ask

- **The word IR is the ground truth for what hardware a design describes:**
  what drives a signal, what is a register or a latch, what clocks and resets
  it. A rule that works this out for itself moves onto the IR, or goes.
- **What the IR drops, the typed body answers:** widths, signs and implicit
  conversions ([I8](ir.md#decisions)). If a question fits neither, extend one
  of them rather than add a third analysis.

## Comments carry no meaning

- **No comment changes what astli does.** An instruction to astli is an
  attribute, as a lint waiver is ([S7](sema.md#decisions)), or a setting in
  `astli.toml`.
- **Another tool's comment directives are read only where a project asks for
  it**, never by default.

## Large changes start as a proposal

- **Write the proposal in the issue before the code** when a change adds a
  crate, a level between the source and the IR, or about 1,000 lines without
  its tests.
- **Keep it to a page:** the problem, the simplest design that could work,
  what is wrong with it if you propose another, and what is left out.
- **If the code outgrows the proposal, stop and update it** rather than open
  a pull request nobody agreed to.

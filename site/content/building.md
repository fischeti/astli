---
description: "Build and run a SystemVerilog testbench with Verilator from an astli package, with no filelist and no build script."
---

# Building and running a testbench

`astli build` compiles a top of your package into a simulation with Verilator, from the files the top needs, in the order they compile, and `astli run` builds it and runs it. You write no filelist and no build script: the package, its dependencies and its `[top]` tables already say everything Verilator needs.

```sh
# Build the package's default top under the dev profile
astli build

# Build a specific top or [top.NAME] table
astli build --top tb_xbar

# Build for speed of simulation rather than of compilation
astli build --release

# Build, then run the simulation with plusargs
astli run --top tb_xbar -- +SEED=3 +verbose
```

`astli build` needs [Verilator](https://verilator.org) 5 or later on your `PATH`. The testbench is written in SystemVerilog: Verilator builds it with `--binary --timing`, so it needs no C++ harness. For a small testbench `astli` has [a simulator of its own](#without-verilator).

## What gets built

The top is chosen as for `astli check --top`: the `--top` you name, else the `default-top` in `[package]`, else the only `[top.NAME]` table. A `[top.NAME]` table's `defines` are passed to Verilator, as are the include directories the design reads its headers from, and its `params` are passed as `-G`, after them any you give `astli build -G NAME=VALUE`.

```toml
[package]
default-top = "tb_xbar"

[top.tb_xbar]
defines = { NUM_MASTERS = 4 }
params = { NumSlaves = 2 }
```

Before Verilator runs, `astli build` checks the design from the top exactly as `astli check --top` does, and stops at the first error. Verilator's own lint and style warnings are turned off, since `astli` has judged the design already; what Verilator still reports, such as a construct it does not support, is shown as it writes it.

The build goes to `.astli/build/verilator/<profile>/<package>/<top>/` in your package, or in the root of its [workspace](workspaces.md), where `<package>` is the package's name, or its directory's without one. The file list `astli` handed Verilator (`files.f`) is there too. The executable is `V<module>` there. With `-D`, the build goes to `<top>/<hash>/` instead, the hash of the defines. `.astli/` keeps itself out of git with a `.gitignore` of its own.

A build that would be made from exactly what the last one was made from is skipped, and says nothing: the same files and headers, byte for byte, the same flags and defines, and the same versions of `astli` and Verilator. Otherwise Verilator recompiles only the C++ that changed, and with [`ccache`](https://ccache.dev) on your `PATH`, `astli` hands it to Verilator so that what was compiled before into the same build directory is reused, even after `astli clean`.

```sh
# Delete every build of the package, every profile's
astli clean
```

`astli clean` leaves patches in `.astli/` where they are.

## Running

`astli run` takes every flag `astli build` does, builds the top unless it is fresh, and runs the simulation. Everything after `--` goes to the simulation as it is written, so a `+define+` there is a plusarg, not a define; give `astli` its defines with `-D` before the `--`.

The simulation runs in your current directory, where a testbench finds the memory images and stimuli it opens by relative path. Its output is `astli run`'s standard output, and `astli run` exits with the simulation's status: a `$fatal`, or a failed immediate assertion, fails the command and so a CI job.

```yaml
- run: astli run --release --top tb_xbar -- +SEED=${{ github.run_number }}
```

!!! note "One compilation unit"
    Verilator reads every file of a build as one compilation unit: a macro defined in one file is still defined in the next, and a class declared at the top level of two files is declared twice. `astli check` treats each file as its own unit, so Verilator can refuse what the check accepted.

## Profiles

The `dev` profile, the default, simulates on one thread, which is fastest for the small models of an edit-and-rerun loop. `--release` selects the `release` profile, which simulates on four threads: a large design runs over twice as fast, for about a tenth more compile time.

Neither profile records waveforms, since tracing lengthens every compile and slows every simulation, and with Verilator needs zlib's headers installed. Pass `--trace` to `astli build` or `astli run` when you want a waveform to debug with:

```sh
astli run --trace       # this build can write waveforms; the next without --trace cannot
```

A traced build replaces the untraced one in the profile's directory, so switching between them rebuilds.

| Knob | `dev` | `release` | Verilator flag |
| :--- | :--- | :--- | :--- |
| `trace` | `false` | `false` | `--trace-fst` |
| `assert` | `true` | `true` | `--no-assert` when `false` |
| `threads` | `1` | `4` | `--threads N` |

Set any of them in `astli.toml`; a profile keeps the defaults it does not write. Flags no knob covers go in the simulator's own table, after every flag `astli` passes:

```toml
[profile.dev]
trace = true            # waveforms in every dev build, without --trace

[profile.release]
threads = 8             # for a design large enough to use them

[profile.release.verilator]
args = ["--x-initial", "fast"]
```

A large design can spend most of its build compiling one C++ file on one core, since a file Verilator generates is as large as the functions in it. `--output-split` starts a new file, and `--output-split-cfuncs` a new function, past a number of statements, so that the compile spreads over the jobs of `-j`:

```toml
[profile.dev.verilator]
args = ["--output-split", "5000", "--output-split-cfuncs", "2000"]
```

Lower numbers split further, but Verilator cannot split every function, and the largest left sets how short the build can be.

`run-args` in the simulator's table goes to every run of what the profile builds, `astli run` and `astli test` alike, before anything you pass after `--`. Use it for a run argument a build flag needs. Verilator's `--x-initial unique`, for example, gives each flop an initial value drawn from the seed only when the run gets `+verilator+rand+reset+2`; without it, every flop starts at 0:

```toml
[profile.dev.verilator]
args = ["--x-initial", "unique"]
run-args = ["+verilator+rand+reset+2"]
```

A Verilator option after `--`, such as `+verilator+rand+reset+0`, overrides the profile's, since Verilator applies its options in order. A plusarg your bench reads takes the first match, so the profile's would win there: give a bench's own option a default in its source instead. Run arguments change no build, and are no part of a test's name.

Each profile builds into a directory of its own, so switching between them does not rebuild the other. So does each set of `-D` defines, in whatever order they are given.

## Without Verilator

`--sim astli`, or `simulator = "astli"` under `[build]`, runs the testbench in `astli`'s own simulator, which needs nothing installed:

```sh
astli run --sim astli --top tb_xbar
astli test --sim astli
```

It compiles the design to machine code in memory, so a run starts a fraction of a second after an edit, where Verilator and a C++ compiler take seconds or minutes. It is a preview: what it runs, and what it writes, may change in any release.

- **What runs:** delays, events, `fork`, tasks, queues, associative arrays, strings, classes, mailboxes, semaphores, `virtual` interfaces, `$urandom`, `randomize` with simple constraints, `$readmemh` and plusargs. A testbench with clocking blocks, `force`, covergroups, DPI or UVM does not run yet; `astli` shows each place that stops it.
- **Constraints:** there is no solver. `inside`, `dist` and comparisons with known values work well; a run ends with an error if 10,000 draws do not meet the rest. `soft`, `unique`, `foreach` and `randc` are not supported.
- **What is left out:** clocked assertions and checkers that a `bind` adds. A warning says how many.
- **Two states in the design:** a register is 0 until its reset, never `x`, and the design reads an `x` of the testbench as 0.
- **How a run ends:** `$finish` with no `$error` or `$fatal` passes, as with Verilator, and `$stop` fails. The run goes on after an `$error`.
- **Profiles:** there are no waveforms. `threads` is the most threads a run may use: it measures itself and stays on one where that is faster, as for most small designs. `[profile.NAME.astli]` takes `run-args`. The seed is `+astli+seed+N`.

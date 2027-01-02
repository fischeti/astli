---
name: astli
description: Format, lint and check SystemVerilog with the `astli` CLI, and manage astli packages and dependencies. Use when editing `.sv`, `.svh`, `.v` or `.vh` files, when a repository has an `astli.toml`, `astli.lock` or `Bender.yml`, or when asked to format, lint, check, elaborate, build a filelist for, or simulate a SystemVerilog design, or to migrate a project from Bender.
---

# astli

`astli` is a SystemVerilog toolchain: a formatter, a linter, a semantic
checker, filelist tools, and a package manager. One binary, one subcommand
per job.

This skill describes the common workflows. The installed binary is the
authority on its own flags: when `astli <command> --help` disagrees with this
file, follow `--help`. The full guide is at <https://astli.dev/>.

If `astli` is not on `PATH`, `uvx astli ...` runs it without installing.

## Files or a package

With no files on the command line, every command but `pickle` works on the
package around the working directory: the nearest `astli.toml` going up,
stopping at the repository root, or the repository root itself if there is
none. It finds every `.sv`, `.svh`, `.v` and `.vh` file, respecting
`.gitignore`, and pulls in the package's dependencies.

Naming files or a filelist turns that off, and astli reads only what it was
given:

```sh
astli lint rtl/alu.sv
astli check -f design.f -I include -D SIM
astli check +incdir+include rtl/*.sv
```

`-f` resolves a filelist's paths from the working directory, `-F` from the
filelist's own directory. Each file is its own compilation unit; if a
filelist relies on macros or `$unit` declarations of a file before, which shows
as `undefined-macro` errors, add `--single-unit` to `check`, `lint` or `elab`.

## Formatting

```sh
astli fmt --check        # exit non-zero if any file would change
astli fmt --diff top.sv  # show the change without writing it
astli fmt top.sv         # rewrite the named files
astli fmt -              # stdin to stdout
```

- **`astli fmt` with no arguments rewrites every file in the package in
  place.** To format text you are holding, pipe it through `astli fmt -`. To
  see what would change, use `--check` or `--diff`.
- The style is fixed, apart from `width`, `indent`, `max-pad` and `exclude`
  under `[fmt]` in `astli.toml`. There are no style flags; don't look for
  them.
- Format code after writing it rather than hand-aligning it: astli aligns
  declarations, ports, assignments and trailing comments into columns, and a
  blank line starts a new alignment group.
- `(* astli_fmt_skip *)` on an item keeps its text as written.
- astli refuses to write output whose tokens differ from the input. If it
  reports that, the formatter has a bug; leave the file alone and report the
  diagnostic.

## Linting

```sh
astli lint                       # the package and its dependencies
astli lint --list                # every rule, its group, level and options
astli lint --fix rtl/*.sv        # apply the fixes rules offer
astli lint --top chip_top        # also run the width, select, signedness, case, latch, clock, clock crossing and reset rules, which elaborate
astli lint --allow lowrisc --warn parameter-name-style rtl/*.sv
```

- Rules sit in groups: `correctness` (deny), `suspicious` and `lowrisc`
  (warn), `restriction` and `portability` (allow), the last for legal code
  a named tool rejects. A `deny` finding exits 1.
- `--allow`, `--warn` and `--deny` have no short forms: `-D` defines a macro.
- Run `astli fmt` after `--fix`, which makes minimal edits.
- Waive a rule on one construct with `(* astli_allow = "rule-name" *)`, or
  several with a comma-separated list. For whole directories, use
  `[lint.paths]` in `astli.toml`. Prefer fixing the code over waiving it, and
  ask before adding waivers. A name that waives nothing is `unused-waiver`,
  which `--fix` removes.
- `unused-signal`, `unused-parameter`, `unused-type`, `unused-subroutine`
  and `unused-genvar` skip a name matching their `ignore` patterns,
  `["*unused*"]` by default in any case, so name a signal meant to be left
  unread `unused_*`. A project's
  `[lint.rules.unused-signal] ignore = [...]` replaces that default.

## Checking a design

```sh
astli check                  # the package and its dependencies
astli check --top soc_top    # elaborate from a top and check what it reaches
astli elab --top soc_top     # print the instance tree, with parameters (a preview)
astli elab --top soc_top --json   # the design as JSON: bodies, parameters, ports, connections
astli elab --top soc_top --ir --json   # the hardware as JSON: registers with clock and reset, drivers, instances
astli elab --top soc_top --stats --depth 2   # flip-flops and latches of each instance, from the source
astli diff HEAD --top soc_top   # what your edits change in the hardware, against the last commit; exits with 1 if anything
astli elab --top soc_top --verilog   # the design as plain Verilog-2005, for a tool such as Yosys
astli check --top tb_fifo -G Depth=8   # with a top's parameter set
```

`check` reports only what a conforming compiler would also reject: undeclared
names, names used before their declaration or declared twice, missing modules, wrong ports and parameters, nets assigned in procedures, multiple drivers. Treat
every error as real, but `unsupported-construct` and `evaluation-limit`,
which say astli itself does not read a construct, so checks nothing that
depends on it: not a bug in the design, and no reason to rewrite it. With
`--top` they are errors outside a class; `--warn-unsupported` makes them
warnings. It reports in the package's files and in those of its
`path` dependencies, so an error there may be the package's to fix, such as
a parameter it passes; a Git dependency's findings are not shown. Without `--top`, instances inside generate blocks are
checked leniently, so pass `--top` for a complete check, or set
`[top.NAME]` tables in `astli.toml`: without `--top`, `check` and `lint`
check from every table, each under its own defines; `--tests` adds every
point of each test (CI, not after every edit), and with `--top` the tops named
and every point. `default-top` is only
for `files`, `elab`, `diff`, `build` and `run`. A `[top.NAME]` table holds what its top needs:
`defines = { SIM = true, W = 8 }` and `params = { Depth = 8, Mode = "fast" }`.
`-G NAME=VALUE` sets a parameter of every top that declares it, over the
table, as Verilator's `-G` does, and fails if no top does; a string needs its quotes, `-G 'Mode="fast"'`. To check that
a design is hardware, set `synthesis = true` in its top's table
(`--top soc_top --synthesis` for files or a filelist): it defines `SYNTHESIS`
and makes a queue, a `fork` or a `$urandom` below the top `not-synthesizable`.
Move such code behind `` `ifndef SYNTHESIS `` or out of the design; an
`initial`, an assertion or a `$display` is ignored, and a `translate_off`
comment does nothing. A variable that only its initial value sets is
`initial-value-only` there: make it a `localparam`, or drive it with
`assign`. To check one
testbench at several configurations, give each its own table with
`top = "tb_fifo"` rather than writing a wrapper module. A hard macro linked only at synthesis, or a standard cell or analog
block a library supplies, is declared by an `extern module` of its ports,
which `check` holds its instances to; that is the fix for an
`unknown-definition` on one. A file of such declarations alone is a stub,
which `files` and `build` leave out of the list.

## Filelists

```sh
astli files --top soc_top            # files the top needs, in compile order
astli files -f all.f --top soc_top --order
astli files -f all.f --emit tops     # modules nothing instantiates
astli files --top soc_top --why rtl/fifo.sv
astli files --emit incdirs
astli pickle -f all.f --top soc_top --order > bundle.sv   # only files named, not a package
```

`files` refuses to write a filelist when any source has an error, since an
unparsed region may hold an instance. Fix the error first.

## Building a testbench

```sh
astli build                  # the default top, dev profile, with Verilator
astli build --top tb_xbar    # a top module, package or [top.NAME] table
astli build --release        # optimised for simulation speed
astli run --trace            # a build that can write waveforms
astli run -- +SEED=3         # build, then run with plusargs after --
```

`build` needs Verilator 5 or later on the `PATH`, and a testbench written in
SystemVerilog. It runs `check` on the top first and stops at an error, so fix
what `check` reports before looking at Verilator's output; what astli does
not read is a warning there, and the build goes on. It writes to
`.astli/build/verilator/<profile>/<package>/<top>/`, at the workspace root
in a workspace, or with `-D` to `<top>/<hash>/`, a directory for each set of
defines: `files.f`, Verilator's output and the executable `V<module>`. Profiles are `[profile.dev]` and
`[profile.release]` in `astli.toml`; add Verilator flags with
`[profile.NAME.verilator] args`, never by editing `files.f`; a file
they name, such as a DPI model's `.cc`, is relative to the manifest.
`run-args` there goes to every `run` and `test` before what follows
`--`, for a run argument a build flag needs, such as
`+verilator+rand+reset+2` beside `--x-initial unique`. A build made
from the same files, flags and versions as the last one is skipped
silently; `astli clean` deletes every build. `run` runs the simulation in the
current directory and exits with its status, so a `$fatal` fails it; pass
defines with `-D` and parameters with `-G` before `--`, since everything after
it is the simulation's.

`--sim astli` on `build`, `run` and `test` simulates with astli's own
simulator instead, a preview that needs no Verilator and starts a run well
under a second after an edit. Try it first for a block's testbench. It runs
classes, mailboxes and `randomize` with simple constraints, but no clocking
blocks, `force`, covergroups, DPI or UVM yet, and says where a testbench needs
them; it warns of the clocked assertions it leaves out, and
it writes no waveforms. Without it or for those, use Verilator.

## Running the tests

A testbench marked `(* astli_test *)` on its `module` (the attribute takes no
value) is a test, and needs nothing in `astli.toml`. `astli test` builds every
test of the package as `build` builds a top, runs them in parallel, and fails
if any does. Add a `[top.NAME]` table of the test's name only for a test that
needs defines, which hold for the whole build, so no attribute can carry
them; the test is then built under it.

```sh
astli test                       # build and run every test
astli test fifo                  # tests whose name contains `fifo`
astli test --exact tb_fifo       # that test alone
astli test --list                # list them, without building
astli test --no-run              # build, run nothing
astli test tb_fifo --seed 1234 --trace   # rerun with a seed, with waveforms
astli test --seeds 4             # each test under 4 random seeds, one build
astli test --junit report.xml    # also a JUnit report
astli test --mutate tb_fifo      # faults in the design this test misses
```

`(* astli_sweep = "1, 2, 16" *)` on a `parameter` declared in a test's body
lists values to build it at, numbers or enum members' names (no
expressions); a bare `(* astli_sweep *)` takes every value of an enum or a
`bit`. A test that sweeps has no `#( ... )` list, which would make its body
parameters local. Each point of the product is built and run on its own,
named `tb_fifo[Depth=16,Mode=Bypass]`, and a filter such as
`astli test 'Depth=16'` selects points by their values. `-G NAME=VALUE`
sets a parameter no sweep names in every test that declares it.
Parameters that change together are no product: sweep an
enum of the bench's own naming each configuration, `(* astli_sweep *)
parameter config_e Config`, and look the values up in a `localparam` table of
struct rows indexed by it, so points read `tb_arbiter[Config=Fixed4]`.
A point is a
top: `--top 'tb_fifo[Depth=16,Mode=Bypass]'` in `check`, `lint`, `files`,
`build` and `run`.

A test passes when its simulation exits with status 0 (`$finish`, no
`$error` or `$fatal`). One that checks a mistake is caught, an assertion in
the design firing, takes `(* astli_test, astli_should_fail = "TEXT" *)`: it
passes only by failing with TEXT in its output, a scope or a tag the
`$error` or `$fatal` message holds, not an exit code. Each run starts in `run/<seed>/` in its build
directory, gets `+astli_root=<package root>` to find its files by, and keeps
its output in `output.log` there. A failure prints the command that repeats
it, with every flag that changed the build or the run and `--trace`, quoted
for a shell; run that rather than `astli run`. A filter matching no test is an error.
Quote a name holding `[`, which zsh globs. `[test] timeout` (seconds) bounds
every run of the package; there is no `[test.NAME]`; `[test] seeds` is
`--seeds` for every run. `[test] features` (own, or `dep/feature`) are on for
every test, whichever command builds it, and off for every other top, so a
synthesis top's table needs no `features = []`.
`astli test -- +verilator+quiet` passes what follows `--` to every run, and
the repeat command carries it. Under several
seeds a run is shown as `<test> seed <N>`, and its repeat command carries
that `--seed`. `-p NAME` runs one package's tests, `--workspace` (or a
virtual root) every package's, each shown as `<package> <test>`.

After writing a testbench, run `astli test --mutate <test>` to see whether it
can fail. It puts one small fault at a time into the package's design files and
runs the test in astli's own simulator. `missed-fault` is a fault that changed
what the design computed while the test passed: add a check, or make one that
only prints call `$error`. `unexercised-logic` is one that never changed
anything: add stimulus. Some missed faults do no harm, so don't aim for none.
Give a long random test fewer rounds with `-G`. It is a preview, and leaves out
tests that don't run in that simulator.

## Dependencies

Dependencies live under `[dependencies]` in `astli.toml`, or come from
`Bender.yml` when `astli.toml` has no `[dependencies]` table. Commands that
need them fetch into a shared cache and pin commits in `astli.lock`.

```sh
astli add https://github.com/pulp-platform/common_cells.git  # latest release
astli add URL --rev main  # track a branch; also --version REQ, --path DIR, --dev
astli add axi --features vip  # require a package the design already holds
astli remove common_cells # drop it, and what features and pins say of it
astli update [NAME]       # re-resolve and rewrite astli.lock
astli tree                # the resolved dependency tree
astli path common_cells   # where a dependency is checked out
astli patch common_cells  # work on a dependency in a local clone
astli patch --remove common_cells
astli snapshot common_cells  # pin the pushed patch commit, drop the patch
```

- Never edit files in the cache (`astli cache dir`); they are read-only and
  shared between projects. To change a dependency, use `astli patch`.
- Don't edit `astli.lock` by hand; run `astli update`.
- A git dependency's submodules are empty directories. If the design reads
  files in one, add `submodules = ["PATH"]` to its entry (a nested one by its
  full path), or `submodules = true` for all of them. An error naming a
  submodule that is not checked out says which one to add.
- A git dependency's Git LFS files are pointers. If an error says a file is a
  Git LFS pointer, add `lfs = true` to the dependency's entry (it needs
  `git-lfs` installed); for the project's own files, run `git lfs pull`.
- Prefer `astli add` and `astli remove` over editing `[dependencies]` by
  hand: they take the name from the dependency's manifest and update the
  lock in one step. Neither works while the dependencies come from
  `Bender.yml`.
- In CI, pass `--locked` so a stale lockfile fails instead of changing.
  Add `--offline` where the cache was filled by an earlier `astli fetch`
  and the run must not clone or fetch. For a checkout that is read-only,
  `--lockfile PATH` keeps its lock elsewhere, also with only a `Bender.yml`.
- An `astli.toml` with a `[workspace]` table is a workspace root: every
  `astli.toml` below it is a member, but those `[workspace] exclude` names.
  `[workspace] members = ["ip/*", "chip/top"]` names them instead, by
  path or glob, and saves walking the repository; each directory it
  names needs an `astli.toml`, or must be excluded.
  The lock, `[resolve]`, patches, `[described]`, `[build]` and
  `.astli/build` are the root's alone; put them there, not in a member.
  A member's `[profile.NAME.verilator]` replaces the root's table whole
  for that member's own builds, its paths relative to the member.
  A command inside a member resolves the whole workspace and builds that
  member's design. `-p NAME` acts on the workspace package of that name
  from anywhere in it, as if run there (`fmt`, `lint`, `check`, `tree`,
  `files`, `elab`, `diff`, `build`, `run`, `test`, `path`, `add`, `remove`,
  `bender export`). `--workspace` runs `fmt`, `lint`, `check`, `tree` or
  `bender export` once per package, root included, and `test` over every
  package's tests at once, and fails if
  any fails: `astli check --workspace` at the root checks every member;
  outside a workspace it runs on the one package.
  A root with `[workspace]` and no `[package]` is virtual: it holds no
  files and depends on nothing, `fmt`/`lint`/`check`/`test`/`tree`/`bender
  export` there act on every member, and `files`/`elab`/`diff`/`build`/`run`/`path`/`add`/`remove` there need
  `-p`.
  Only its `[workspace]`, `[resolve]`, `[described]`, `[build]`,
  `[profile]`, `[fmt]` and `[lint]` are read; dependencies, tops and
  `[test]` go in a member.
  Members format and lint with the root's `[fmt]` and `[lint]`, and set
  only what differs in their own, key by key; put a repository's style at
  its root, not in each member.

## Coming from Bender

To move a project from `Bender.yml` to `astli.toml`, or to translate a
Bender command, read [references/bender.md](references/bender.md) first.

## Language server

This plugin starts `astli lsp` for `.sv`, `.svh`, `.v` and `.vh` files when
`astli` is on `PATH`. After each edit you are shown what `lint` and `check`
report for the file in the design around it. That includes what the
`[top.NAME]` tables' builds get wrong, so after an edit there is no need to
run either command. Run them before finishing, since the server reports only
the files that are open. The `LSP` tool answers from the same design:

- go to definition and find references follow a name across the package and
  its dependencies;
- hover on a name gives its type and width as elaborated, a parameter's value
  and what the tops set it to, a port's direction, and what a macro call
  expands to;
- document and workspace symbols list what files declare.

## Reading diagnostics

`--diag short` prints one `file:line:col: severity[code]: message` line per
diagnostic, and `--diag json` one JSON object per line on stderr, with ranges
and any fix. Use one of these when parsing output. `-q` drops the status
lines and keeps errors and results.

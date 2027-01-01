---
description: "How astli reads SystemVerilog: each file as written, for formatting and syntax lint, or the whole preprocessed and elaborated design, for check."
---

# Files and designs

`astli` reads code in one of two ways, depending on the command.

## Analysis modes

### As written

Used by `astli fmt` and by the lint rules that read only syntax. Each file is read on its own, as it is on disk:

- An `` `include `` is not followed.
- A macro is not expanded, and no `+define+` applies.
- Every branch of an `` `ifdef `` is read.

So what `fmt` and these rules do with a file depends on that file alone, and a file can be formatted and linted even when it does not compile.

### As a design

Used by `astli check`, `astli elab`, `astli files`, `astli pickle`, `astli build`, and the lint rules that read the design, such as `unused-signal`. Files are read as a compiler reads them:

- Includes are followed through the include directories, and macros are expanded with the defines in effect.
- The modules, interfaces, programs and packages every file declares are known to every other.
- An instance or a connection a macro writes counts like any other.

!!! note "Separate compilation units"
    Each file is its own compilation unit. A declaration outside any `module`, `interface` or `package` belongs to its file, and other files cannot see it, nor its macros. For a filelist that relies on it, see [one compilation unit](#one-compilation-unit).

## Defining a design

Named no files, every command but `astli pickle` reads the design from the current [package](packages.md) and its [dependencies](dependencies.md). Otherwise it reads the files and filelists you name:

```sh
astli check -f design.f                    # Load files from a filelist
astli check +incdir+include rtl/*.sv       # Pass files and an include directory
astli check -f design.f -I include -D SIM  # Combine a filelist with additional flags
```

### Filelists and flags

`astli` reads the usual filelist options:

- `-f <path>` reads a filelist whose relative paths are relative to the current directory.
- `-F <path>` reads one whose relative paths are relative to the filelist itself.
- `+incdir+<dir>` or `-I <dir>` adds an include directory.
- `+define+<NAME>=<VAL>` or `-D <NAME>=<VAL>` defines a macro.

A filelist may name environment variables, as `$ROOT` or `${PROJ_DIR}`. One that is not set is an error.

A file named more than once, by one filelist or several, is read once, where it is first named.

### One compilation unit

Some filelists name a file of macros among the sources, and expect the files after it to see them, as Verilator and most other tools have it. `--single-unit` makes `check`, `lint` and `elab` read a filelist that way:

```sh
astli check -f design.f --top soc_top --single-unit
```

The files are then read in the filelist's order as one compilation unit. A `` `define ``, a `` `timescale `` or a `` `default_nettype `` stays in force in the files after it, and those files see what it declares or imports outside a module.

What the files mean then depends on their order, which only a filelist states, so the flag is an error in a [package](packages.md) or for files named alone. It also takes longer, since each file has to wait for the one before. In new code, `` `include `` the header that defines the macros, and put shared declarations in a package.

## Top-level modules and elaboration

A **top** is the module elaboration starts from, usually the chip or the testbench, which nothing else instantiates.

Without `--top`, `astli check` checks every module on its own, at its default parameters, and nothing says which generate branches are built.

With `--top`, it builds the instance tree from the top, as a simulator would. Every instance gets the parameters it is given, and every generate condition and loop is decided. What the tree does not build is not checked, so a testbench no top reaches cannot fail the run.

A package can be a top too, as in `astli check --top my_pkg`. It instantiates nothing, so the run checks the package and the packages it imports, and nothing else. A module, interface or program of the same name is the one built.

```sh
# Discover modules that are not instantiated by anything else in the design
astli files -f design.f --emit tops

# Inspect the elaborated instance tree for a top module
astli elab -f design.f --top soc_top

# Check the design with full hierarchical elaboration
astli check -f design.f --top soc_top
```

!!! tip "Configuring tops in `astli.toml`"
    A top that needs defines, such as `SIMULATION`, or parameters set, can have a [`[top.NAME]`](reference/manifest.md#topname) table. `--top NAME` then applies them. Without `--top`, `astli check` and `astli lint` check every table, and `default-top` names the one `files`, `elab`, `build` and `run` build.

!!! tip "Setting a top's parameters"
    `-G NAME=VALUE` sets a parameter of each top that declares it, as Verilator's `-G` does, so `check` and `elab` see the configuration a simulation builds: `astli check --top tb_fifo -G Depth=8`. It is an error if no top declares it. A value is a number, sized or not, or a string in quotes: `-G 'Mode="fast"'`.

!!! tip "Multiple tops"
    `--top` may be given more than once, as `--top soc_top --top test_harness`, to check several trees in one run.

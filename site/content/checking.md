---
description: "astli check resolves names across a whole SystemVerilog design and reports what a compiler would reject: undeclared names, port mismatches and multiple drivers."
---

# Checking

`astli check` reads the whole design, resolves names across its files, and reports what a SystemVerilog compiler would reject.

```sh
astli check -f src.f                  # Check the design a filelist names
astli check +incdir+include rtl/*.sv  # Check files, with an include directory
astli check -f src.f --top soc_top    # Elaborate from a top, and check what it builds
astli check                           # Check the current package and its dependencies
```

It reports, among others:

- A name nothing declares: a signal, type, package, member, or module. Also a name used before its declaration, or declared twice in one scope.
- A port or parameter that the instantiated definition doesn't have, too many positional connections, or a connection made twice.
- A net, such as a `wire`, an `input` or an untyped port, assigned in a procedural block.
- A variable driven from more than one place, such as two `always_ff` blocks, an `assign`, or an output port. Drivers of separate bits don't clash.

The [check diagnostics reference](reference/check.md) lists every diagnostic.

## Only what is certain

`check` reports a problem only when it is sure of it. Where it can't know, it says nothing:

- Without `--top`, nothing says which generate branches are built, so a definition missing inside a generate block is a warning, not an error.
- With `--top`, `check` decides every generate condition and loop. It reports on what the tops build, and nothing that no top reaches, such as another testbench, can fail the run.
- In a package with [`[top.NAME]`](reference/manifest.md#topname) tables, `check` without `--top` checks from every table, each under its own `defines`, and reports a finding several tables meet once. `-G NAME=VALUE` then sets the parameter in every table's top that declares it, and fails only if none does.
- `check --tests` also checks every point of every [test](testing.md) the package marks, each under its test's table, as `astli test` checks them before building; CI is the place for it, since `check` after every edit need not elaborate every bench. `--top 'tb_fifo[Depth=16]'` checks one point, and `--tests --top soc_top` checks the top named and every point. `--tests` takes no files named, which are no package's. `lint --tests` does the same for the lint rules that read the design.
- A class that extends one `astli` can't see, such as a UVM base class, may have members declared there, so an unknown member of such a class isn't reported.
- After a missing include or a construct that doesn't parse, a name the missing code might have declared isn't reported.
- A hierarchical name such as `u_sub.reg_field` is checked as far as `check` can follow it.

## Tops that are synthesized

Queues, delays and classes are legal SystemVerilog, and a testbench is made of them, so `check` says nothing about them until you say that a top is synthesized:

```toml
[top.soc_top]
synthesis = true
```

Then `check` works out the hardware every module below `soc_top` describes, and reports what describes none as [`not-synthesizable`](reference/check.md):

```text
rtl/fifo.sv:8:30: error[not-synthesizable]: a queue is not synthesizable
```

- `SYNTHESIS` is defined for such a top, as synthesis tools do, unless its `defines` set it. Simulation code between `` `ifndef SYNTHESIS `` and `` `endif `` is then left out, and `astli files` writes the define too.
- What synthesis ignores is no error: an `initial` or `final` block, an assertion, a `$display`, a delay on an assignment.
- A variable that only its initial value sets, `logic both = a & b;` or a table that nothing assigns, is an [`initial-value-only`](reference/check.md) error where hardware reads it: it works in simulation, and synthesis ignores the value. Make it a `localparam`, or drive it with `assign`. A register's initial value, a `const` table and a ROM that an `initial` block fills are no error.
- Code a synthesis tool may accept, but `astli` doesn't lower to hardware yet, such as a gate or a memory written on two clocks, is an [`unsupported-construct`](reference/check.md) instead. It's no mistake in your design, and `--warn-unsupported` makes it a warning.
- A process that waits for a reset's edge has to take the reset: one that tests no reset is `not-synthesizable`, and one that then loads anything but a constant, since it tests the wrong level or assigns a register beside the reset's `if`, is an `unsupported-construct`. An input counts as a constant if every instance of the module gives it the same one.
- A `// synthesis translate_off` comment has no effect, since the standard gives comments no meaning. Use `` `ifndef SYNTHESIS `` instead.
- When you check files or a filelist instead of a package, `--synthesis` says it of the tops `--top` names: `astli check -f src.f --top soc_top --synthesis`.

## What astli does not read

Where `astli` meets code it does not read, or a construct whose type or value it does not work out, it checks nothing that depends on it, and says so once, where the construct stands, as [`unsupported-construct`](reference/check.md) or [`evaluation-limit`](reference/check.md). One construct is one finding, however many checks it leaves undone.

- With `--top`, such a finding in what the tops build is an error, so a design `check --top` passes is one `astli` read whole. Elsewhere, and without `--top`, it is a warning.
- Inside a class, in a method, a property or a constraint, it is always a warning: `astli` reads a class as declared, at its parameters' defaults, and does not build it for a top.
- `--warn-unsupported` makes each a warning, for a design that uses a construct `astli` does not read yet.
- [`astli build`](building.md), `run` and `test` check the tops before building them and report these as warnings: the simulator may read what `astli` does not.
- `astli lint` and the language server report none of them.

## Hard macros and cell libraries

A block that has no source, such as an SRAM, a PLL, a standard cell or analog IP, can be declared with `extern module`:

```systemverilog
extern module sram_256x32 #(parameter int unsigned NumWords = 256)
  (input logic CLK, input logic CEN, input logic WEN,
   input logic [$clog2(NumWords)-1:0] A, input logic [31:0] D, output logic [31:0] Q);
```

`check` holds every instance to the declared ports and parameters, and counts the outputs as drivers. `astli elab` shows the block as an `extern` leaf. If a file also has the module's body, such as a behavioural model, the body replaces the declaration, and the two don't count as declaring the name twice.

Without a declaration, an instance of such a block is an `unknown-definition` error: `check` can't judge an instance of nothing. With `--top`, it is only a warning in a module the tops don't build, such as a wrapper of a memory macro that is in the filelist but not used by this configuration. To check a design against a library you don't have the source of, put a declaration for each block it uses in a file of its own, a stub:

```systemverilog
// cells.sv
extern module AND2_X1 (input logic A, input logic B, output logic Y);
extern module DFF_X1 (input logic CK, input logic D, output logic Q);
```

Name the stub with the design's files, or keep it in the package, where `check` finds it like any other file. `check` then reports a wrong connection as `unknown-port` and the rest. A file holding nothing but `extern` declarations stays out of the list `astli files` writes and the one `astli build` compiles, since the tool given the list gets the blocks from the library itself.

## The instance tree: `astli elab`

`astli elab` prints the tree a top builds:

```sh
astli elab -f src.f --top soc_top
```

Inside a package, it reads the package and its dependencies as `astli check` does, so naming the top is enough. A [`[top.NAME]`](reference/manifest.md#topname) table applies here too, and when the manifest sets `default-top` or has a single table, `astli elab` alone builds that top.

For each instance, it shows:

- The instance's path in the tree.
- The value of each parameter in its definition's parameter port list, a `localparam` there too, or of each `parameter` of a definition that has no list.
- The generate blocks it builds, the branches it chose, and the loops it unrolled.
- An instance of a definition that is missing, or whose parameters `astli` couldn't evaluate.

```text
soc_top #(NumCores = 32'sd2)
  u_core[1:0]: core #(Width = 32'sd32, cfg_t = core_cfg_t)
  g_cache
    u_cache: cache #(Ways = 32'sd4)
```

### The design as JSON

`astli elab --json` writes the elaborated design as one JSON document for a program to read. Each body appears once: a definition with its parameters decided, which every instance that decides them alike shares. A body lists:

- Every parameter its definition declares, body `localparam`s too, with its type, its value, and whether that is the definition's default.
- Every port, with its direction, its type, and its width.
- What it holds: each instance with the body it gets and what each of its ports is connected to, each generate block with what that holds, and each gate, missing definition, and construct `astli` couldn't decide.

```json
{
  "tops": [{"name": "soc_top", "definition": "soc_top", "body": 0}],
  "bodies": [
    {
      "id": 0, "definition": "soc_top", "keyword": "module", "path": "rtl/soc_top.sv", "line": 3, "extern": false,
      "parameters": [{"name": "NumCores", "local": false, "kind": "value", "type": "bit signed [31:0]", "value": "32'sd2", "integer": 2, "parts": null, "default": true}],
      "ports": [{"name": "clk_i", "interface": false, "direction": "input", "type": "logic", "width": 1}],
      "children": [
        {"kind": "instance", "name": "u_core", "definition": "core", "body": 1, "dims": [[1, 0]], "path": "rtl/soc_top.sv", "line": 12,
         "connections": [{"port": "clk_i", "text": "clk_i"}]}
      ]
    }
  ]
}
```

A value is written as a SystemVerilog literal, with `integer` beside it where it fits in 64 bits. A value or a body `astli` couldn't work out is `null`.

A struct and an array are also taken apart, in `parts`: a struct as an object with a key for each member, and an array as a list from its lowest index up, so `parts[2]` is element 2 of an array declared `[3:0]` or `[0:3]`. A member or an element is a number where it fits in 64 bits, and a literal as a string where it doesn't:

```json
{"name": "Cfg", "local": false, "kind": "value", "type": "cfg_t",
 "value": "40'd34359738369", "integer": 34359738369, "parts": {"Depth": 8, "Ports": [1, 0]}, "default": true}
```

A Python script reads a member by its name:

```python
import json, subprocess

command = ["astli", "elab", "-q", "--json", "--top", "soc_top"]
design = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)
for body in design["bodies"]:
    for parameter in body["parameters"]:
        if parameter["name"] == "Cfg":
            print(body["definition"], parameter["parts"]["Depth"])
```

### The hardware as a graph

`astli elab --ir` writes the hardware each module describes: its ports and signals, what drives each of them, and what each port of its instances is connected to. Generate blocks and interfaces are flattened into the module, so a signal is named through them, as `gen_lane[0].bus.valid`. An assignment and a connection are given as the operations that compute their value, each a line of its own with its width. A process is given as the registers (`reg`), latches (`latch`) and assignments it describes, whatever its keyword is. What `astli` can't turn into hardware, such as a `fork` or a write of `'z`, is `opaque`: the graph says which bits it reads and writes, not what it computes.

```console
$ astli elab --ir -f src.f --top counter
module counter at counter
  input clk_i: logic
  output count_o: logic [3:0]
  output last_o: logic
  %0: 1 = clk_i
  %1: 4 = count_o
  %2: 4 = 4'd1
  %3: 4 = add %1 %2
  %4: 4 = count_o
  %5: 4 = 4'd15
  %6: 1 = eq %4 %5
  reg posedge %0 %3: always_ff at rtl/counter.sv:6:3
    reads clk_i, count_o
    writes count_o
  assign %6: assign at rtl/counter.sv:9:10
    reads count_o
    writes last_o
```

With `--json` too, `astli elab --ir --json` writes the same graph for a program to read: each module with its `signals`, the ports first, its `values`, its `nodes` and its `instances`. A value and a module are named by their `id`, which is also their place in the list, and a signal by its name. The clock of a register is a value, so a script looks up what that reads:

```python
import json, subprocess

command = ["astli", "elab", "-q", "--ir", "--json", "--top", "soc_top"]
design = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)
for module in design["modules"]:
    for node in module["nodes"]:
        if node["kind"] == "reg":
            clock = module["values"][node["clock"]]
            for part in node["writes"]:
                print(module["definition"], part["signal"], node["edge"], clock.get("signal"))
```

A node's `reads` and `writes` name the bits of each signal from `low` up. Both `low` and `width` are `null` where only running the design decides which bits an index picks, and `certain` is `false` where `astli` assumes the use rather than knows it. An opaque node or connection gives its `cause`.

### The flip-flops of each instance

`astli elab --stats` counts the flip-flops and latches of each instance, with all that is below it. `--depth` shows only so many levels below the top:

```console
$ astli elab --stats --depth 2 -f src.f --top serial_link_synth -D SYNTHESIS
                                                              flip-flops  in arrays  latches
serial_link_synth                                                  2,490      1,798        0
  i_slink: slink                                                   2,490      1,798        0
    i_serial_link_data_link: slink_link_layer                      1,040        896        0
    gen_phy_channels[0].i_slink_phys_layer: slink_phys_layer         619        512        0
    gen_reg_cdc.i_cdc_cfg: apb_cdc                                   484        210        0
    i_serial_link_protocol: slink_prot_layer                         202        180        0
    i_serial_link_reg: slink_reg                                     144          0        0
    (its own)                                                          1          0        0
```

- **In arrays** are the flip-flops of registers that are written by rows at an index that is not constant, such as the storage of most FIFOs. A synthesis tool may use a memory for them instead. A register file that compares the index with each word's number is not one.
- Instances of the same module with the same parameters whose names differ only in an index share a line, which counts them all, and the lines below it are those of one of them. An instance with no flip-flops and no latches is not shown.
- **(its own)** is what the module holds outside its instances.

The counts are of the source, before a synthesis tool optimizes it. What nothing in its module reads is left out, and so is what only an assertion or a `$display` reads, since synthesis removes it. What `astli` can't count, such as an instance of an `extern module`, is listed in a warning.

### The design as plain Verilog

`astli elab --verilog` writes that hardware as Verilog-2005, for a tool that reads less SystemVerilog than `astli` does, such as Yosys or Icarus Verilog:

```console
$ astli elab --verilog -f src.f --top soc_top -D SYNTHESIS > soc_top.v
$ yosys -p "read_verilog soc_top.v; synth -top soc_top"
```

Every type, parameter, interface, generate block, loop, and function is worked out already. What the tool reads differs from the source in a few ways:

- Each port and signal is one vector of its bits, whatever its type. A packed value keeps its bit order. In an unpacked array the element at the left bound is lowest, and in an unpacked struct the first member.
- A signal of an interface or a generate block is named through it, as `\bus.valid `.
- A module built with two sets of parameters is two modules, the second named `fifo_1`.
- An `extern module` is not written, since a library holds it. Its instances keep its name and are given the parameters that differ from their defaults, as in `sram #(.NumWords(32'd256)) u_mem (...)`.
- A memory is one register as wide as all its words, so a synthesis tool finds no RAM in it, and may be slow on a large one.

A module that holds something `astli` can't turn into hardware is not written, nor one with an instance of a module no file declares. Each cause is an error, and the run fails, though the other modules are still written. `-D SYNTHESIS` leaves out code a project guards for simulation. An `initial` that sets a signal, as with `$readmemh`, and a variable's initial value are left out with a warning.

!!! warning "A preview"
    `astli elab` is a preview: what it writes, the tree, the JSON, the graph, the counts and the Verilog alike, may change in any release. Each run says so in a note, which `-q` leaves out.

## What a change does to the hardware: `astli diff`

`astli diff` compares the hardware that two versions of a design describe, rather than their text. Here an update of a library turned a module into a wrapper, and also gave its data registers a reset:

```console
$ astli diff old new -f src.f --top isochronous_spill_register
isochronous_spill_register at isochronous_spill_register
  ~ register i_cc_isochronous_spill_register.gen_isochronous_spill_register.mem_q: was `gen_isochronous_spill_register.mem_q`; now has an asynchronous reset: negedge `src_rst_ni` to 2'd0  [src/isochronous_spill_register.sv:86 -> src/cc_isochronous_spill_register.sv:87]
1 of 1 module changed
```

A version is a git revision or a directory. Without a second one, the first is compared with the current directory, so this shows what your edits since the last commit do:

```sh
astli diff HEAD --top soc_top
```

Each version is read as [`astli elab`](#the-instance-tree-astli-elab) reads it in that directory, with the same flags. A revision is checked out into a temporary directory, so a dependency with a `path` outside the repository isn't found there.

Each module that differs is followed by the ports, registers, latches, signals, instances and connections that do:

| | |
|---|---|
| `+` | Only the new version has it. |
| `-` | Only the old version has it. |
| `~` | It does something else, or has another clock or reset. |
| `?` | It is written differently, and random inputs showed no difference. That doesn't prove that there is none. |

- A change is shown where it is made, and not at the signals that it feeds.
- A new name for a register, a wire or a module alone is no difference, and neither is logic that moved to other signals or into a wrapper.
- What no hardware reads is left out, such as a register that only an assertion reads.
- A module built with several sets of parameters is compared for each. Places that change in the same way are shown once, and so are lines that differ only in an index.
- Code that `astli` can't turn into hardware is compared by its text.

The command exits with 1 if anything is shown, also if all of it is `?`, and with 0 if the hardware is the same.

!!! warning "A preview"
    `astli diff` is a preview: what it writes may change in any release. Each run says so in a note, which `-q` leaves out.

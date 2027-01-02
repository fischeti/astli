---
description: "Reference for astli.toml, the manifest of an astli SystemVerilog package: sources, include directories, features, dependencies and tops."
---

# `astli.toml` manifest reference

The `astli.toml` file at your package root defines metadata, source search paths, features, dependencies, and toolchain configurations.

All keys in `astli.toml` are optional. Relative paths are resolved against the directory containing `astli.toml`. File patterns support standard glob syntax: `*` matches within a single path segment, while `**` crosses directory separators.

```toml
[package]
name = "my_soc"
sources = ["hw"]
include-dirs = ["hw/include"]
exclude = ["hw/scripts/**"]
dev = ["hw/tb/**"]
default-top = "tb_soc"

[top.tb_soc]
defines = { SIMULATION = true }
params = { NumCores = 4 }

[top.soc_fpga]
top = "soc"
defines = { FPGA = true, CLK_MHZ = 100 }

[test]
timeout = 120
seeds = 4
features = ["vip"]

[build]
simulator = "verilator"

[profile.dev]
trace = true

[profile.release.verilator]
args = ["--x-initial", "fast"]

[features]
default = ["vip"]
vip = { sources = ["hw/vip/**"], include-dirs = ["hw/vip/include"], dependencies = ["axi/vip"] }

[dependencies]
axi = { git = "https://github.com/pulp-platform/axi.git", version = "0.39" }
common_cells = { git = "https://github.com/pulp-platform/common_cells.git", version = "1.38", features = ["asic"] }
idma = { git = "https://github.com/pulp-platform/iDMA.git", rev = "master" }
tech = { path = "../tech" }

[dev-dependencies]
common_verification = { git = "https://github.com/pulp-platform/common_verification.git", version = "0.2" }

[overrides]
tech_cells_generic = ["tc_sram", "tc_clk_*"]

[resolve]
pinned = ["common_cells"]

[described.tech_cells_generic]
exclude = ["src/fpga/**"]

[workspace]
members = ["ip/*"]
exclude = ["ip/vendor"]

[fmt]
width = 100
indent = 2
max-pad = 12
exclude = ["hw/vendor"]

[lint]
warn = ["restriction"]

[lint.paths]
"hw/vendor/**" = { allow = ["lowrisc"] }

[tool.regtool]
files = ["hw/regs.hjson"]
```

## `[package]`

Defines basic package identity and file discovery boundaries.

| Key | Default | Description |
| :--- | :--- | :--- |
| `name` | *(optional)* | Name identifier of the package. |
| `sources` | `["."]` | Glob patterns of the design's `.sv`, `.svh`, `.v` and `.vh` files, but those `dev` or a feature's `sources` names. A pattern naming a directory names every file below it; one whose directory, before any wildcard, does not exist is an error. |
| `include-dirs` | `["include"]` | Header search directories exported to downstream packages depending on this one. |
| `exclude` | `[]` | Glob patterns of files to ignore (applied in addition to `.gitignore`). |
| `dev` | `[]` | Glob patterns of internal files (such as testbenches) compiled only when working directly in this package, never by downstream dependents. They name files anywhere below the root, under `sources` or not; a pattern that matches no file is an error. |
| `default-top` | *(optional)* | Default top module or `[top.NAME]` table that `files`, `build`, `run`, `elab` and `diff` elaborate from when `--top` is omitted. `check` and `lint` check every table instead. |

See [Packages](../packages.md) for details.

## `[top.NAME]`

Configures elaboration roots, target-specific preprocessor defines, and parameter values for top-level modules. Used by `check`, `lint`, `elab`, `files`, `build`, `run` and `test` to eliminate repetitive command-line flags. When generating filelists, `astli files` outputs these defines as `+define+` plusargs.

| Key | Default | Description |
| :--- | :--- | :--- |
| `top` | `NAME` | The root module, interface, or program to elaborate from. |
| `defines` | `{}` | Preprocessor macros defined for every file in the hierarchy, by name. A string or an integer is the macro's body; `true` defines it without one, as `-D NAME` does. |
| `params` | `{}` | Parameters of the top module, by name. An integer is a number and a string is a SystemVerilog string. A parameter a test sweeps is set by each of its points, and naming it here is an error. |
| `features` | `default` | The package's own [features](../features.md) the top is built with, in place of `default`. A test gets `[test] features` besides. `--features` on the command line adds to them. |
| `synthesis` | `false` | Whether the top is [synthesized](../checking.md#tops-that-are-synthesized): `check` then reports what it builds that is not hardware, and `SYNTHESIS` is defined unless `defines` sets it. |
| `clocks` | `{}` | The clocks of the top, each by its name with the list of signals that carry it, by their paths below the top, as `spi = ["u_spi.clk_i"]`. Read by the lint rule [`clock-crossing`](../linting.md#clock-crossings). |

- **Top resolution**: Passing `--top NAME` selects the `[top.NAME]` table if defined, or falls back to resolving a module named `NAME`. `--top 'tb_fifo[Depth=16]'` selects a point of a [test](../testing.md#sweeping-parameters), under the test's table.
- **Default tops**: If `--top` is omitted, `check` and `lint` elaborate from every table, and with `--tests` from every point of each test too; with `--top` and `--tests`, from the tops named and every point: tops with the same `defines` and `features` together, tests apart from the other tops where `[test] features` names any, and the others apart, each under its own, and a finding several of them meet is reported once. `files`, `build`, `run` and `elab`, which describe one design, use `default-top` if specified in `[package]`, or the table if only one `[top.NAME]` exists, and otherwise ask for `--top`.
- **Macro precedence**: Command-line `-D` flags override macros defined in manifest tables. If tops named together by `--top` define one macro two ways, it is an error. Their `features` are joined, with the defaults unless every table names its own.
- **Parameters**: `check`, `lint` and `build` elaborate each top with its own `params`, so two tables can build the same module in different configurations, even in one run. `-G NAME=VALUE` on the command line sets a parameter of every top that declares it, over the tables, and fails only if none does. `astli files` writes no parameters, since a filelist has no form for them that every tool reads.
- **Root-only**: Only `[top]` tables in the root manifest are evaluated; dependency tops are private to those dependencies.

## `[test]`

Configures every test of the package: a module marked `(* astli_test *)`.

| Key | Default | Description |
| :--- | :--- | :--- |
| `timeout` | *(none)* | Seconds a run of a test may take before it is ended and fails. |
| `seeds` | *(none)* | Random seeds each test runs under, from one build, in place of the one its name gives; `--seeds` overrides it, and `--seed` runs one. |
| `features` | `[]` | [Features](../features.md#features-for-your-own-tests) every test is built with, whichever command builds it, and never a dependent or another top: one of the package's own by name, or a dependency's as `dep/feature`. A run of every file, without a top, builds the tests among them, and so gets them too. `--no-features` turns them off. |

Each package's `[test]` is its own, a workspace member's too; a virtual root's is not read. See [Testing](../testing.md).

## `[build]`

Configures how `astli build` compiles a top into a simulation.

| Key | Default | Description |
| :--- | :--- | :--- |
| `simulator` | `"verilator"` | The simulator a build drives, `"verilator"` or, as a preview, [`"astli"`](../building.md#without-verilator); `--sim` overrides it. |

Only the root manifest's `[build]` is read, and in a workspace the workspace root's. See [Building and running a testbench](../building.md).

## `[profile.NAME]`

Configures the `dev` profile, which `astli build` uses by default, and the `release` profile, which `--release` selects. A profile keeps the defaults of the keys it does not write; any other profile name is an error.

| Key | `dev` | `release` | Description |
| :--- | :--- | :--- | :--- |
| `trace` | `false` | `false` | Whether the simulation can write waveforms (FST with Verilator); `--trace` turns it on for one build. |
| `assert` | `true` | `true` | Whether assertions are checked. |
| `threads` | `1` | `4` | The threads the simulation runs on; more help a large design and slow a small one. |

`[profile.NAME.verilator]` takes `args`, a list of Verilator flags passed after every flag `astli` passes. Verilator runs in the directory of the manifest that wrote the table, so a path in `args`, such as a DPI model's `model/model.cc`, is relative to it, and a change to a file an arg names rebuilds. It also takes `run-args`, a list passed to every run of what the profile builds, by `astli run` and `astli test`, after `astli`'s own and before what follows `--`; they are passed as written, rebuild nothing, and are no part of a test's name. Only the profiles of the package a command acts on are read, never a dependency's, since a dependency's would change a build that never chose it. In a workspace, a member's apply over the workspace root's: each `[profile.NAME.verilator]` table the member writes replaces the root's of that profile whole, each knob it writes replaces the root's, and the rest is the root's; see [Profiles in a workspace](../workspaces.md#profiles). `[profile.NAME.astli]` takes `run-args` alone.

## `[features]`

Defines optional or target-specific compilation configurations.

The special `default` key lists the features enabled when another package depends on this one without saying otherwise, and when a command runs in the package itself, unless a `[top.NAME]` table names its own. Every other key defines a feature table:

| Key | Description |
| :--- | :--- |
| `sources` | Glob patterns of the files this feature adds to the design. They name files anywhere below the root, under `[package] sources` or not; a pattern that matches no file is an error, even while the feature is off. |
| `include-dirs` | Additional header include paths activated with this feature. |
| `dependencies` | Activates dependent features (`"dep/feature"`) or makes an entire dependency optional (`"dep"`). |

See [Features and overrides](../features.md).

## `[dependencies]` and `[dev-dependencies]`

Declares external IP libraries and sub-packages.

| Key | Description |
| :--- | :--- |
| `git` | Remote Git repository URL. |
| `version` | Semver version requirement matching repository `vX.Y.Z` tags. |
| `rev` | Specific Git branch name, tag, or commit hash (alternative to `version`). |
| `path` | Filesystem path to a local package directory (alternative to `git`). |
| `features` | List of features to activate on the dependency. |
| `default-features` | Set to `false` to disable the dependency's `default` feature set. |
| `submodules` | With `git`: the paths of the repository's submodules to check out, a nested one by its full path, or `true` for every one, recursively. Default: none. See [Submodules](../dependencies.md#submodules). |
| `lfs` | With `git`: `true` to fetch the files the repository stores with Git LFS, through the `git-lfs` program, rather than leave their pointers. Default: `false`. See [Git LFS](../dependencies.md#git-lfs). |

`[dependencies]` are exposed transitively to parent projects, while `[dev-dependencies]` are only compiled for internal tests and simulations within the local package.

!!! note "Bender fallback"
    If no `[dependencies]` table is present in `astli.toml`, `astli` will automatically look for and parse dependencies from an adjacent `Bender.yml`. See [Coming from Bender](../bender.md).

## `[overrides]`

Enables foundry or platform cell substitutions. Each key names a dependency, mapped to an array of module, package, or interface names to substitute. Wildcards (`*`) are supported:

```toml
[overrides]
tech_cells_generic = ["tc_sram_*", "tc_clk_gate"]
```

See [Overrides](../features.md#overrides).

## `[resolve]`

Configures dependency resolution solver preferences.

| Key | Description |
| :--- | :--- |
| `pinned` | Array of package names where the root package's requirement strictly overrides all downstream versions. |

In a workspace, only the workspace root's `[resolve]` is read, and every member's requirement of a pinned package counts as the root's, so the members must agree on it.

## `[described.NAME]`

Describes source files and header directories for an upstream dependency that lacks an `astli.toml` manifest of its own.

Only descriptions declared in the root package's manifest, in a workspace the workspace root's, are evaluated, and they are automatically disabled once the dependency provides its own `astli.toml`.

| Key | Default | Description |
| :--- | :--- | :--- |
| `sources` | `["."]` | Glob patterns of the dependency's design files, as its own `[package] sources` would be, relative to the dependency root. |
| `include-dirs` | `["include"]` | Header search directories exported to dependents, relative to the dependency root. |
| `exclude` | `[]` | Glob patterns of files to ignore within the dependency, relative to the dependency root. |
| `features` | `{}` | Its features, written as its own [`[features]`](#features) would be, `default` included; each has `sources` and `include-dirs`, and no `dependencies`. |

See [Describing unmanifested dependencies](../dependencies.md#describing-unmanifested-dependencies-described).

## `[workspace]`

Makes the package the root of a workspace: every `astli.toml` below it in the same repository is a member, or with `members` each directory it names, and they share one lock. The table may be empty. A manifest with `[workspace]` and no `[package]` is a virtual root, which holds no files of its own; of its other tables only `[resolve]`, `[described.NAME]`, `[build]`, `[profile.NAME]`, `[fmt]` and `[lint]` are read. A member's `[fmt]` and `[lint]` apply over the root's; see [One style](../workspaces.md#one-style).

| Key | Default | Description |
| :--- | :--- | :--- |
| `members` | none | Paths and glob patterns of directories, relative to the manifest, each a member; every directory named must hold an `astli.toml`. Without it, every `astli.toml` below is found by walking the repository. See [Naming the members](../workspaces.md#naming-the-members). |
| `exclude` | `[]` | Glob patterns of directories, relative to the manifest, whose `astli.toml` is not a member. Without `members`, the walk does not enter them; with it, each is matched against a directory the list names, not those above it. |

See [Workspaces](../workspaces.md).

## `[fmt]`

Sets automated code layout and formatting rules for `astli fmt`. In a workspace member, each key it sets replaces the root's, and `exclude` adds to the root's.

| Key | Default | Description |
| :--- | :--- | :--- |
| `width` | `100` | Maximum line width in columns before wrapping. |
| `indent` | `2` | Number of spaces per indentation level. |
| `max-pad` | `12` | Maximum padding spaces inserted to vertically align tokens in columns. |
| `exclude` | `[]` | Glob patterns of files to leave unformatted, relative to the manifest; a directory excludes everything below it. Applies to files passed on the command line as well. |

See [Formatting](../formatting.md#configuration) and [Excluding files](../formatting.md#excluding-files-from-formatting).

## `[lint]`

Configures project-wide lint rule severities and waivers. In a workspace member, its style and levels apply over the root's, and the root's `paths` over both, then its own.

| Key | Description |
| :--- | :--- |
| `extends` | A shared style to start from: the name of a `[dev-dependencies]` entry, or a path relative to the manifest to a TOML file or to a directory holding an `astli.toml`. Its `[lint]` levels and rule options apply first, and this table's over them. A style may not itself set `extends` or `paths`. |
| `allow` | List of rules or rule groups to silence across the package. |
| `warn` | List of rules or rule groups to report as warnings without failing builds. |
| `deny` | List of rules or rule groups to enforce strictly as fatal errors (exit code 1). |
| `paths` | Map of file glob patterns to nested `{ allow, warn, deny }` severity tables for targeted path-based waivers. |

See [Linting](../linting.md#waivers) and [Sharing lint styles](../linting.md#sharing-a-style-extends).

### `[lint.rules.RULE]`

Sets the options of the rule `RULE`. Each key is an option of that rule, and its value a list of strings that replaces the option's default, `true` or `false` for an option that is a flag, or a string for `marker` and `kind`.

```toml
[lint.rules.parameter-name-style]
case = ["ALL_CAPS"]

[lint.rules.port-name-suffix]
input  = ["i_*"]
output = ["o_*"]
inout  = ["io_*"]
```

| Key | Rules | Description |
| :--- | :--- | :--- |
| `case` | the `*-name-style` rules | Casings the name's body may take: `lower_snake_case`, `ALL_CAPS`, `CamelCase`, `camelCase`. |
| `patterns` | the `*-name-style` rules, `generate-label-prefix` | Patterns the name must match, each spelled out or with a `*`; what the name holds from the first `*` to the last is its body, and a name spelled out has none, so `case` does not apply to it. |
| `input`, `output`, `inout` | `port-name-suffix` | Patterns a port of that direction must match, each spelled out or with a `*`. |
| `ignore` | `unused-signal`, `unused-parameter`, `unused-type`, `unused-subroutine`, `unused-genvar` | Names never reported, each spelled out or a pattern with a `*`, matched ignoring case. An empty list reports every name. |
| `formals` | `shadowed-declaration` | `true` to report a function's or task's formal that is named as a signal around it as well. `false` by default. |
| `allow` | `unknown-system-name` | System task and function names never reported, each spelled out or a pattern with a `*`, matched exactly. An empty list reports every name the standard does not have. |
| `allow` | `conditional-macro` | Macros an `` `ifdef ``, `` `ifndef `` or `` `elsif `` may test, each spelled out or a pattern with a `*`, matched exactly. Empty by default, so that every macro the file does not define is reported. |
| `allow` | `forbid-attribute`, `forbid-macro` | Attribute or macro names never reported, though `names` matches them, each spelled out or a pattern with a `*`, matched exactly. Empty by default. |
| `items` | `missing-doc-comment` | What needs a doc comment: `module`, `parameter`, or both, as by default. |
| `kind` | `reset-kind` | A string, how a register is to reset: `"async"`, `"all-async"`, which also reports a register without a reset, or `"sync"`. Unset by default, so that nothing is reported. |
| `marker` | `missing-doc-comment` | A string, what a line comment starts with to be a doc comment. `"///"` by default. |
| `names` | `forbid-attribute`, `forbid-macro` | Attribute or macro names reported, each spelled out or a pattern with a `*`, matched exactly. Empty by default, so that nothing is reported. `forbid-attribute` never reports `astli_allow`. |
| `safe` | `clock-crossing` | Modules, or signals of a module as `otp_ctrl.fuses_o`, whose [clock crossings](../linting.md#clock-crossings) are never reported, each spelled out or a pattern with a `*`, matched exactly. Empty by default. |

In `patterns`, `input`, `output`, `inout`, `ignore`, `allow`, `names` and `safe`, `{package}` stands for the name of the package being linted: in a workspace member, the member's, also in a pattern the root sets. It is an error when that package has no `name`, when the pattern, the name in place, matches no SystemVerilog identifier, or when the files linted are in no package.

See [Naming styles](../linting.md#naming-styles) for each rule's defaults.

## `[tool]`

Holds the configuration of other tools, so that a CI script, a generator or a wrapper around astli can keep its settings in the package's manifest. By convention each tool takes a table of its own name, `[tool.NAME]`.

astli reads past the table: any keys and values are accepted, in any manifest, a dependency's or a workspace member's included, and none is checked or warned about. It is the only table astli accepts without knowing it, so a misspelt table such as `[lnit]` is still an error.

```toml
[tool.regtool]
files = ["hw/regs.hjson"]
```

A tool reads `astli.toml` itself. To read a dependency's, find its checkout with [`astli path NAME`](cli.md#astli-path). astli does not pass a workspace root's `[tool]` tables on to its members; whether they apply there is the tool's to decide.

---
description: "The environment variables astli reads, and the command-line flag each one stands for."
---

# Environment variables reference

You can configure global behavior for `astli` using environment variables. Command-line flags always take precedence over corresponding environment variables.

| Environment Variable | Equivalent CLI Flag | Default | Description |
| :--- | :--- | :--- | :--- |
| `ASTLI_JOBS` | `--jobs <N>` | `0` (all CPU cores) | Number of parallel worker threads to allocate for parsing, formatting, and analysis. |
| `ASTLI_DIAGNOSTICS` | `--diag <FORMAT>` | `pretty` | How diagnostics are written: `pretty`, `short`, `github`, `json` or `gitlab`. See [Diagnostic formats](diagnostics.md). |
| `ASTLI_OFFLINE` | `--offline` | unset | When set, nothing is cloned or fetched: dependencies resolve over the cache as it is, and a run fails naming the repository and commit the cache lacks. |
| `ASTLI_LOCKFILE` | `--lockfile <FILE>` | unset | The lock to read and write instead of `astli.lock` beside the package's manifest. It is written for a package with only a `Bender.yml` too. |
| `NO_COLOR` | `--color never` | unset | When set to anything but an empty string, nothing is coloured, even on a terminal. |
| `CLICOLOR_FORCE` | `--color always` | unset | When set to anything but an empty string, output is coloured even when piped. `NO_COLOR` wins over it. |
| `ASTLI_CACHE_DIR` | *(none)* | Platform cache directory | Filesystem path where `astli` downloads, caches, and checks out external Git dependencies. Defaults to `$XDG_CACHE_HOME/astli`, or `~/.cache/astli` where that is not set (Linux and macOS), or `%LOCALAPPDATA%\astli\cache` (Windows). |

!!! tip "Environment variable expansion in filelists"
    `astli` automatically expands environment variables referenced inside EDA filelists (`.f`), supporting both `$VAR` and `${VAR}` syntax. If a referenced environment variable is not set, `astli` raises an error identifying the missing variable.

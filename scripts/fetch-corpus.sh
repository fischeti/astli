#!/usr/bin/env bash
#
# Populates the gitignored `corpus/` with real SystemVerilog to test against,
# `sv-tests/` with the conformance suite `scripts/sv-tests.py` runs,
# `eda-benchmarks/` with PULP's EDA benchmark designs, and `rtl-bench/` with
# craft-eda's.
# Each repo is pinned, and gets the `astli.toml` and `astli.lock` that
# `scripts/corpus/` holds for it, if any: a manifest describes one commit of
# its repo, so the pin moves on purpose, with the manifest in the same
# commit. Records the commit of each repo in corpus/MANIFEST.
#
#     scripts/fetch-corpus.sh [--sv-tests | --eda-benchmarks | --rtl-bench | --repo NAME]
#
# `--sv-tests` fetches the suite alone, `--eda-benchmarks` and `--rtl-bench`
# those designs alone, and `--repo` the corpus repo of that name alone, as
# CI does.
#
# Deliberately small. Add repos when there is a question they would answer.

set -euo pipefail

# Each a URL, the commit it is pinned to, and the directory it goes in if
# not the URL's last part.
repos=(
    "https://github.com/pulp-platform/common_cells e73baaec2ca665cd80c3c384e9258e35242b829c"
    "https://github.com/openhwgroup/cva6 742dc82a0c706e0a3bfb98b709fd3ee06d50d12a"
    "https://github.com/lowRISC/ibex 35c95d7a1324bcb6cd0a89c4276949301e8b4823"
    "https://github.com/lowRISC/opentitan 478afb033bb2d3e62cb4c5dd097f578de461b2b5"
    "https://github.com/pulp-platform/axi 70b8e54fd460e3308e58be596ceb3566a6e3576e"
    "https://github.com/pulp-platform/FlooNoC c48b6456079b634ccce94231f619bf5990d18331"
    "https://github.com/pulp-platform/cheshire 6c6dd5e834347f72c7be31cd6c41021ec293c5b9"
    "https://github.com/pulp-platform/iDMA a6b1d6657c03998b6df0baf905d7babd006ba614"
    "https://github.com/pulp-platform/snitch_cluster 8142c0f2da6b08dd60f2169d15fb4079a9f44a76"
    # Accellera's UVM 1.2 as released, which the testbenches of OpenTitan,
    # ibex and cva6 are built against; Accellera publishes it as a tarball.
    "https://github.com/chipsalliance/uvm-verilator c68f035f9c8e965807082495c5a667729afe3aa8 uvm"
)

# Kept out of `corpus/`: its tests are deliberately invalid as often as not,
# and every corpus test holds all of `corpus/` to being real code.
svtests="https://github.com/chipsalliance/sv-tests"
# Pinned too: `scripts/sv-tests.py` lists the tests expected to fail, and CI
# fails when that list goes stale. Move it on purpose.
svtests_rev="c4229f3bd5220e6d3ba8f390e5d09c87e462e9c7"

# Designs prepared for synthesis, each variant with its own filelist and
# top. Kept out of `corpus/` too, since they are patched copies of much of
# it. Released as a tarball, so pinned by version and checksum.
benchmarks="https://github.com/pulp-platform/eda-benchmarks"
benchmarks_version="0.2.0"
benchmarks_sha256="0ba4f7711e2e841387537f3a7a4f96f95259fc0edfa87cf464182dd8357025b1"

# Upstream RTL as written, each variant with its filelist, top, include
# directories and defines in `MANIFEST.toml`. Kept out of `corpus/` since
# much of it is generated, by Chisel and register tools, rather than written.
rtlbench="https://github.com/craft-eda/rtl-bench"
rtlbench_version="0.1.0"
rtlbench_sha256="115304f09226058afe2d269a2fb4ce36a222d1b167700e4f786ff230a4ea2f65"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
corpus="$root/corpus"

# No submodules: cva6 in particular pulls in gigabytes of toolchain and
# verification IP that contain no SystemVerilog we need.
fetch() {
    local url="$1" dir="$2" rev="${3:-HEAD}"
    echo "==> $(basename "$url")"
    if [ ! -d "$dir" ]; then
        git init -q "$dir"
        git -C "$dir" remote add origin "$url"
    fi
    git -C "$dir" fetch --depth 1 origin "$rev"
    git -C "$dir" reset --hard FETCH_HEAD
}

# A tarball is kept in `$tarball_cache` and checked against its checksum
# each time, so that one download serves every fetch: CI caches the
# directory. The designs are extracted afresh all the same, as the repos are
# reset.
tarball_cache="${XDG_CACHE_HOME:-$HOME/.cache}/astli-corpus"

# The release asset `$2` of the repo `$1`, extracted into `$4`, checked
# against the SHA-256 `$3`.
fetch_tarball() {
    local url="$1" asset="$2" sha256="$3" dir="$4"
    echo "==> $(basename "$dir")"
    local tarball="$tarball_cache/$(basename "$asset")"
    mkdir -p "$tarball_cache"
    if ! echo "$sha256  $tarball" | shasum -a 256 -c --status 2>/dev/null; then
        # Release downloads fail now and then with a 5xx, which a retry
        # usually gets past.
        curl -fsSL --retry 5 -o "$tarball" "$url/releases/download/$asset"
        echo "$sha256  $tarball" | shasum -a 256 -c --quiet
    fi
    rm -rf "$dir"
    mkdir "$dir"
    tar -xzf "$tarball" -C "$dir" --strip-components 1
}

fetch_benchmarks() {
    fetch_tarball "$benchmarks" \
        "v$benchmarks_version/pulp-benchmarks-v$benchmarks_version.tar.gz" \
        "$benchmarks_sha256" "$root/eda-benchmarks"
}

fetch_rtlbench() {
    fetch_tarball "$rtlbench" \
        "v$rtlbench_version/rtl-bench-v$rtlbench_version.tar.gz" \
        "$rtlbench_sha256" "$root/rtl-bench"
}

# The repo `$1` names, of `repos`, with the manifests `scripts/corpus/`
# holds for it: a workspace's members' too, each where its directory is.
fetch_repo() {
    local url rev name
    read -r url rev name <<<"$1"
    name="${name:-$(basename "$url")}"
    fetch "$url" "$corpus/$name" "$rev"
    local overlay="$root/scripts/corpus/$name"
    if [ -d "$overlay" ]; then
        (cd "$overlay" && find . -name astli.toml -o -name astli.lock) |
            while read -r file; do cp "$overlay/$file" "$corpus/$name/$file"; done
    fi
}

if [ "${1:-}" = --eda-benchmarks ]; then
    fetch_benchmarks
    exit 0
fi

if [ "${1:-}" = --rtl-bench ]; then
    fetch_rtlbench
    exit 0
fi

if [ "${1:-}" = --repo ]; then
    mkdir -p "$corpus"
    for repo in "${repos[@]}"; do
        read -r url _ name <<<"$repo"
        if [ "${name:-$(basename "$url")}" = "${2:?--repo needs a name}" ]; then
            fetch_repo "$repo"
            exit 0
        fi
    done
    echo "no corpus repo is called $2" >&2
    exit 1
fi

fetch "$svtests" "$root/sv-tests" "$svtests_rev"
# The libraries its tests are tagged with; the rest of its submodules are
# cores and toolchains, gigabytes of them.
git -C "$root/sv-tests" submodule update --init --depth 1 \
    third_party/tests/uvm third_party/tests/uvm-1.2
if [ "${1:-}" = --sv-tests ]; then
    exit 0
fi

mkdir -p "$corpus"
for repo in "${repos[@]}"; do
    fetch_repo "$repo"
done

# Only UVM's sources: its documentation holds a second copy of them, and its
# examples are testbenches of their own, which clash by name as one.
find "$corpus/uvm" -mindepth 1 -maxdepth 1 ! -name src ! -name .git ! -name 'LICENSE*' \
    -exec rm -rf {} +

fetch_benchmarks
fetch_rtlbench

{
    echo "# Fetched $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    for repo in "${repos[@]}"; do
        read -r url _ name <<<"$repo"
        name="${name:-$(basename "$url")}"
        printf '%s\t%s\t%s\n' "$name" "$(git -C "$corpus/$name" rev-parse HEAD)" "$url"
    done
    printf '%s\t%s\t%s\n' sv-tests "$(git -C "$root/sv-tests" rev-parse HEAD)" "$svtests"
    printf '%s\tv%s\t%s\n' eda-benchmarks "$benchmarks_version" "$benchmarks"
    printf '%s\tv%s\t%s\n' rtl-bench "$rtlbench_version" "$rtlbench"
} >"$corpus/MANIFEST"

echo
cat "$corpus/MANIFEST"
echo
echo "SystemVerilog files: $(find "$corpus" \( -name '*.sv' -o -name '*.svh' -o -name '*.v' -o -name '*.vh' \) | wc -l | tr -d ' ')"

#!/usr/bin/env python3
"""Runs four designs in the simulator and in Verilator.

They are two cores of `rtl-bench`, CV32E40P and CVA6, that run CoreMark from a
memory beside them, a Snitch cluster whose nine cores run a loop, and
serial_link with its pins looped back, all in a bench from `sim-bench/`.
Verilator and the simulator's C are compiled by the same compiler, with
`-march=native`. Each has to take the same number of cycles and end with the
same sum over what it has written, or this exits 1.

    scripts/fetch-corpus.sh --rtl-bench
    scripts/sim-bench.py [--cc clang] [-k cva6]

It needs a `clang` for RISC-V with `lld`, to compile the program, and Verilator
5. CoreMark is fetched at the commit pinned below.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "scripts/sim-bench"
WORK = ROOT / "target/sim-bench"
COREMARK = "https://github.com/eembc/coremark"
COMMIT = "96a71e474305e2ba177bcc5427a46f5429582bc8"

# Each design's bench, the files of its filelist that others stand in for, and
# how its program is compiled.
DESIGNS = {
    "cv32e40p": (
        ["cv32e40p.sv"],
        [],
        ["--target=riscv32", "-march=rv32imc_zicsr", "-mabi=ilp32"],
        0,
    ),
    "cva6": (
        ["cva6_sram.sv", "cva6.sv"],
        ["tc_sram_stubs.sv"],
        ["--target=riscv64", "-march=rv64imac_zicsr", "-mabi=lp64"],
        0x8000_0000,
    ),
    # Nine cores beside a memory that they share.
    "snitch_cluster": (
        ["cva6_sram.sv", "snitch_cluster.sv"],
        ["tc_sram_stubs.sv"],
        ["--target=riscv32", "-march=rv32imafd_zicsr", "-mabi=ilp32d"],
        0,
    ),
    # Its clocks make others, and it runs no program.
    "serial_link": (["serial_link.sv"], [], None, 0),
}
# Four of it beside each other, as designs with many cores are.
DESIGNS["cva6-x4"] = DESIGNS["cva6"]

# What these do for a simulation only is to write a trace of each instruction,
# which would take longer than the cluster does.
TRACED = {"snitch.sv", "snitch_cc.sv"}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--cc", default="cc", help="what compiles the C")
    parser.add_argument("-k", dest="only", default="", help="those with this name")
    args = parser.parse_args()

    WORK.mkdir(parents=True, exist_ok=True)
    build = ["cargo", "build", "--release", "-p", "astli-sim", "--example", "simulate"]
    said = run([*build, "--message-format=json-render-diagnostics"], cwd=ROOT)
    simulate = re.findall(r'"executable":"([^"]+)"', said)[-1]

    same = True
    print(f"{'':<13}{'':<24}{'ready after':>12}{'speed':>12}")
    for core, (wrapper, without, flags, origin) in DESIGNS.items():
        if args.only not in core:
            continue
        dir = WORK / core
        dir.mkdir(exist_ok=True)
        design, _, copies = core.partition("-")
        program = compile_program(dir, design, flags, origin)
        filelist = dir / "bench.f"
        top = "four" if copies else "bench"
        wrapper = wrapper + ["four.sv"] * bool(copies)
        filelist.write_text(whole_filelist(dir, design, wrapper, without))

        results = verilator(dir, filelist, top, program, args.cc)
        results += astli(simulate, dir, filelist, top, program, args.cc)
        for name, ready, _, _, speed in results:
            print(f"{core:<13}{name:<24}{ready:>10.2f} s{speed:>8.0f} kHz")
        ends = {(cycles, sum) for _, _, cycles, sum, _ in results}
        if len(ends) != 1:
            print(f"{core}: they end differently: {sorted(ends)}", file=sys.stderr)
            same = False
    return 0 if same else 1


def run(command: list, **options) -> str:
    done = subprocess.run(
        [str(it) for it in command],
        check=False,
        stdout=subprocess.PIPE,
        text=True,
        **options,
    )
    if done.returncode:
        sys.exit(f"{command[0]} failed: {done.stdout[-2000:]}")
    return done.stdout


def compile_program(
    dir: Path, design: str, flags: list[str] | None, origin: int
) -> Path:
    program = dir / "program.bin"
    if flags is None:
        program.write_bytes(b"")
        return program
    compiler = ["clang", *flags, "-nostdlib", "-fuse-ld=lld", "-Wl,--oformat=binary"]
    own = BENCH / f"{design}.S"
    if own.exists():
        run([*compiler, f"-Wl,-Ttext={origin}", own, "-o", program])
        return program
    source = WORK / "coremark"
    if not source.exists():
        run(["git", "init", "-q", source])
        run(["git", "fetch", "-q", "--depth=1", COREMARK, COMMIT], cwd=source)
        run(["git", "checkout", "-q", "FETCH_HEAD"], cwd=source)
    parts = ["list_join", "main", "matrix", "state", "util"]
    run(
        [*compiler, "-mcmodel=medany", "-O2", "-w", "-ffreestanding", "-fno-builtin"]
        + ["-DITERATIONS=1", "-DPERFORMANCE_RUN=1", f"-I{BENCH}", f"-I{source}"]
        + [f"-Wl,-T,{BENCH / 'link.ld'},--defsym=origin={origin}"]
        + [BENCH / "start.S", BENCH / "core_portme.c"]
        + [source / f"core_{part}.c" for part in parts]
        + ["-o", program]
    )
    return program


def whole_filelist(dir: Path, core: str, wrapper: list[str], without: list[str]) -> str:
    variant = ROOT / f"rtl-bench/designs/{core}/variants/default"
    # Verilator defines it, and the simulator has to read the same text.
    lines = ["+define+VERILATOR=1"]
    for line in (variant / "filelist.f").read_text().split():
        prefix = "+incdir+" if line.startswith("+incdir+") else ""
        path = line.removeprefix(prefix)
        if path.startswith("+"):
            lines.append(line)
        elif Path(path).name in TRACED:
            text = (variant / path).read_text()
            off = r"// pragma translate_off.*?// pragma translate_on"
            file = dir / Path(path).name
            file.write_text(re.sub(off, "", text, flags=re.DOTALL))
            lines.append(str(file))
        elif Path(path).name not in without:
            lines.append(f"{prefix}{(variant / path).resolve()}")
    lines += [str(BENCH / file) for file in wrapper]
    return "\n".join(lines) + "\n"


def verilator(dir: Path, filelist: Path, top: str, program: Path, cc: str) -> list:
    cxx = {"cc": "c++", "gcc": "g++", "clang": "clang++"}.get(cc, cc)
    model = dir / "verilator"
    begun = time.monotonic()
    run(
        ["verilator", "--cc", "--exe", "--build", "-j", os.cpu_count(), "-O3"]
        + ["--x-assign", "0", "--x-initial", "0", "--no-assert", "-Wno-fatal"]
        + ["-Wno-lint", "-Wno-style", "--top-module", top]
        + ["--prefix", "Vbench", "-Mdir", model]
        + ["-CFLAGS", "-O3 -march=native", "-MAKEFLAGS", "OPT_FAST=-O3"]
        + ["-MAKEFLAGS", f"CXX={cxx}", "-MAKEFLAGS", f"LINK={cxx}"]
        + ["-f", filelist, BENCH / "main.cpp"],
        stderr=subprocess.DEVNULL,
    )
    ready = time.monotonic() - begun
    # CVA6 writes a trace to where it runs.
    ended = best([model / "Vbench", program], cwd=dir)[-1]
    return [("Verilator", ready, *ended)]


def astli(
    simulate: str, dir: Path, filelist: Path, top: str, program: Path, cc: str
) -> list:
    command = [simulate, filelist, top, "clk_i", "--program", program]
    environment = {**os.environ, "CC": cc}
    plain = best([*command, "--no-pgo"])
    # The third run of the program is as fast as it gets, and what is recorded
    # for the C comes after it.
    through_c = [*command, "--runs", "3", "--c", dir / "c"]
    said = run(through_c, env=environment)
    ready, compiled = (float(it) for it in re.findall(r"(?:after|in) ([\d.]+) s", said))
    recorded = ends(said)[3]
    # What it takes until the C runs, the recorded cycles too.
    ready_c = ready + recorded[0] / recorded[2] / 1e3 + compiled
    found = best(through_c, env=environment)
    return [
        ("astli, no PGO", ready, *plain[0]),
        ("astli", ready, *found[2]),
        ("astli, as C", ready_c, *found[4]),
    ]


def ends(said: str) -> list[tuple[int, str, float]]:
    found = re.findall(r"(\d+) cycles, sum (\w+), ([\d.]+) kHz", said)
    return [(int(cycles), sum, float(speed)) for cycles, sum, speed in found]


def best(command: list, **options) -> list[tuple[int, str, float]]:
    """How each run of the program ends, at the most speed of three times."""
    runs = [ends(run(command, **options)) for _ in range(3)]
    return [max(each, key=lambda it: it[2]) for each in zip(*runs)]


if __name__ == "__main__":
    sys.exit(main())

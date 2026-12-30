#!/usr/bin/env python3
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Compare the speed of the port, the C library and the npm package.

    compare_engines.py time -o times.tsv [--runs N] [--sides S,...] [--only name,...] [--js name=dir ...]
    compare_engines.py tables times.tsv
    compare_engines.py figure times.tsv figure.svg
    compare_engines.py values [--only name,...] [--js name=dir ...]

`time` runs `ast-bench engines` and js/bench/engines.mjs in turn, so that a
change in what else the computer is doing falls on all of them, and writes
every time. `tables` prints the medians as Markdown, and `figure` draws those
of the two cameras. `values` compares the coordinates the engines give.

Build what it runs first:

    tools/perf/build_c_engine.sh release
    cargo build --release -p ast-bench --features c-oracle
    tools/build_js.sh --require-wasm-opt
"""

import argparse
import array
import collections
import datetime
import math
import os
import pathlib
import platform
import statistics
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
CASES = ROOT / "crates/ast-bench/engines.txt"
AST_BENCH = ROOT / "target/release/ast-bench"
JS_BENCH = ROOT / "js/bench/engines.mjs"
SIDES = ",".join(str(2**i) for i in range(13))
COLUMNS = "run\tcase\tdir\tn\tengine\tseconds"
CAMERAS = {
    "roman": ("Roman WFI", 4088 * 4088),
    "lsst2": ("LSSTCam", 4072 * 4000),
}
BAD = -sys.float_info.max

Key = collections.namedtuple("Key", "case dir n engine")


def output(*cmd):
    """Run a command and return its output, ending the program if it fails."""
    done = subprocess.run([str(c) for c in cmd], stdout=subprocess.PIPE, text=True, cwd=ROOT)
    if done.returncode:
        sys.exit(f"failed: {' '.join(str(c) for c in cmd)}")
    return done.stdout


def js_builds(args):
    """Return the options that select each build of the package."""
    builds = [[]]
    for item in args.js:
        name, _, where = item.partition("=")
        builds.append(["--engine", name, "--package", where])
    return builds


def fingerprint(args):
    """Describe what is timed, and on what."""
    info = (ROOT / "target/perf/c/release/build-info.txt").read_text().split("\n")
    cpu = platform.processor()
    if sys.platform == "darwin":
        cpu = output("sysctl", "-n", "machdep.cpu.brand_string").strip()
    lines = [
        "commit: " + output("git", "describe", "--always", "--dirty", "--exclude=*").strip(),
        "date: " + datetime.date.today().isoformat(),
        f"machine: {cpu}; {platform.platform()}",
        "rustc: " + output("rustc", "--version").strip(),
        "c: " + "; ".join(line for line in info if line),
        "node: " + output("node", "--version").strip(),
        f"load average: {os.getloadavg()[0]:.1f} before",
    ]
    lines += [f"package: {item}" for item in args.js]
    return lines


def time(args):
    """Time every case on every engine, and write each time taken."""
    pick = ["--only", args.only] if args.only else []
    native = [AST_BENCH, "engines", "--engine", "both", "--sides", args.sides] + pick
    commands = [native] + [["node", JS_BENCH, "--sides", args.sides] + pick + b for b in js_builds(args)]
    with open(args.output, "w") as out:
        out.writelines(f"# {line}\n" for line in fingerprint(args))
        out.write(COLUMNS + "\n")
        for run in range(1, args.runs + 1):
            for command in commands:
                for line in output(*command).splitlines():
                    out.write(f"{run}\t{line}\n")
            out.flush()
            print(f"run {run} done", file=sys.stderr)


def read_times(path):
    """Return the median time of each key, in seconds per call."""
    times = collections.defaultdict(list)
    with open(path) as lines:
        for line in lines:
            if line.startswith("#") or line.strip() == COLUMNS:
                continue
            _, case, way, n, engine, seconds = line.split("\t")
            times[Key(case, way, int(n), engine)].append(float(seconds))
    return {key: statistics.median(value) for key, value in times.items()}


def read_cases():
    """Return the name of each case, and whether it is an image."""
    lines = [line.split() for line in CASES.read_text().splitlines() if line and line[0] != "#"]
    return {name: kind == "image" for name, kind, *_ in lines}


def number(value):
    """Format a number to three figures."""
    if value >= 100:
        return f"{value:.0f}"
    return f"{value:.3g}" if value < 1 else f"{value:.2f}" if value < 10 else f"{value:.1f}"


def nearest(times, case, way, engine, n):
    """Return the largest number of points timed, up to n."""
    return max((k.n for k in times if k[:2] == (case, way) and k.engine == engine and k.n <= n), default=None)


def tables(args):
    """Print the medians as Markdown tables."""
    times = read_times(args.times)
    engines = list(dict.fromkeys(k.engine for k in times))
    head = " | ".join(engines)
    ratios = [e for e in engines if e not in ("rust", "c", "rust-nan")]
    rule = " | ".join(["---:"] * len(engines))

    print("## Seconds for every pixel of a detector\n")
    print(f"| Camera | Direction | {head} |\n| --- | --- | {rule} |")
    for case, (title, pixels) in CAMERAS.items():
        for way in ("forward", "inverse"):
            cells = []
            for engine in engines:
                n = nearest(times, case, way, engine, 1 << 24)
                cells.append("-" if n is None else number(times[Key(case, way, n, engine)] / n * pixels))
            print(f"| {title} | {way} | {' | '.join(cells)} |")

    for case, (title, _) in CAMERAS.items():
        for way in ("forward", "inverse"):
            print(f"\n## {title}, {way}: nanoseconds a point\n")
            print(f"| Points | {head} |\n| ---: | {rule} |")
            for n in sorted({k.n for k in times if k[:2] == (case, way)}):
                cells = [times.get(Key(case, way, n, e)) for e in engines]
                print(f"| {n} | {' | '.join('-' if c is None else number(c / n * 1e9) for c in cells)} |")

    more = "".join(f" {e} / rust-nan | {e} / c |" for e in ratios)
    for kind, title in ((True, "Images"), (False, "Mappings")):
        for way in ("forward", "inverse"):
            print(f"\n## {title}, {way}: nanoseconds a point of a 256 x 256 grid\n")
            print(f"| Case | {head} | rust / c | rust-nan / c |{more}")
            print(f"| --- | {rule} | ---: | ---: |{' ---: | ---: |' * len(ratios)}")
            for case in (c for c, image in read_cases().items() if image == kind):
                row = {}
                for engine in engines:
                    n = nearest(times, case, way, engine, 65536)
                    if n is not None:
                        row[engine] = times[Key(case, way, n, engine)] / n * 1e9
                if len(row) < len(engines):
                    continue
                cells = [number(row[e]) for e in engines]
                cells += [f"{row[e] / row['c']:.2f}" for e in ("rust", "rust-nan")]
                for engine in ratios:
                    cells += [f"{row[engine] / row[e]:.2f}" for e in ("rust-nan", "c")]
                print(f"| {case} | {' | '.join(cells)} |")

    print(f"\n## Microseconds for a call with one point\n\n| Case | Direction | {head} |\n| --- | --- | {rule} |")
    for case in read_cases():
        for way in ("forward", "inverse"):
            cells = [times.get(Key(case, way, 1, e)) for e in engines]
            if all(cells):
                print(f"| {case} | {way} | {' | '.join(number(c * 1e6) for c in cells)} |")

    print(f"\n## Milliseconds to read an image and simplify its Mapping\n\n| Case | {head} |\n| --- | {rule} |")
    for case in (c for c, image in read_cases().items() if image):
        cells = [times.get(Key(case, "load", 1, e)) for e in engines]
        if any(cells):
            print(f"| {case} | {' | '.join('-' if c is None else number(c * 1e3) for c in cells)} |")


# The figure ------------------------------------------------------------------

INK, FAINT, GRID = "#191919", "#666666", "#e4e4e4"
SERIES = {
    "rust": ("Rust", "#1757ac"),
    "rust-nan": ("Rust, NaN path", "#84b9f3"),
    "c": ("C", "#f47230"),
    "js": ("JavaScript", "#00b894"),
}
PANEL_W, PANEL_H, LEFT, TOP, GAP_X, GAP_Y = 300, 190, 46, 70, 74, 62


def panel(times, case, way, x0, y0):
    """Draw millions of points a second against the points in a call."""
    title = CAMERAS[case][0] + (", pixels to sky" if way == "forward" else ", sky to pixels")
    lines = {}
    for engine in SERIES:
        found = sorted((k.n, k.n / t / 1e6) for k, t in times.items() if k[:2] == (case, way) and k.engine == engine)
        if found:
            lines[engine] = found
    top = max(v for line in lines.values() for _, v in line)
    step = next(s for s in (1, 2, 5, 10, 20, 50) if top / s <= 5)
    height = step * math.ceil(top * 1.02 / step)
    span = math.log10(1 << 24)

    def at(n, v):
        return x0 + math.log10(n) / span * PANEL_W, y0 + PANEL_H * (1 - v / height)

    out = [f'<text x="{x0}" y="{y0 - 12}" fill="{INK}" font-weight="600">{title}</text>']
    for i in range(int(height / step) + 1):
        _, y = at(1, i * step)
        out.append(f'<line x1="{x0}" x2="{x0 + PANEL_W}" y1="{y:.1f}" y2="{y:.1f}" stroke="{GRID}"/>')
        out.append(f'<text x="{x0 - 8}" y="{y + 4:.1f}" fill="{FAINT}" text-anchor="end">{i * step}</text>')
    for exponent, label in ((0, "1"), (2, "100"), (4, "10 thousand"), (6, "1 million")):
        x, y = at(10**exponent, 0)
        out.append(f'<text x="{x:.1f}" y="{y + 18:.1f}" fill="{FAINT}" text-anchor="middle">{label}</text>')
    for engine, line in lines.items():
        path = " ".join(f"{x:.1f},{y:.1f}" for x, y in (at(n, v) for n, v in line))
        color = SERIES[engine][1]
        out.append(
            f'<polyline points="{path}" fill="none" stroke="{color}" stroke-width="2" '
            'stroke-linejoin="round" stroke-linecap="round"/>'
        )
    # Each line's last value and color, moved apart where two would overlap.
    ends = sorted((at(*line[-1])[1], line[-1][1], SERIES[engine][1]) for engine, line in lines.items())
    last = -math.inf
    for y, v, color in ends:
        last = max(y, last + 14)
        x = x0 + PANEL_W + 6
        out.append(f'<line x1="{x}" x2="{x + 8}" y1="{last:.1f}" y2="{last:.1f}" stroke="{color}" stroke-width="2"/>')
        out.append(f'<text x="{x + 12}" y="{last + 4:.1f}" fill="{INK}">{number(v)}</text>')
    return out


def figure(args):
    """Draw the speed of the two cameras' transforms."""
    times = read_times(args.times)
    width = LEFT + 2 * PANEL_W + GAP_X + 56
    height = TOP + 2 * PANEL_H + GAP_Y + 48
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" '
        'font-family="Helvetica, Arial, sans-serif" font-size="12">',
        "<!-- Copyright 2026 Association of Universities for Research in Astronomy (AURA) -->",
        "<!-- SPDX-License-Identifier: LGPL-3.0-or-later -->",
        f'<rect width="{width}" height="{height}" fill="#ffffff"/>',
        f'<text x="{LEFT}" y="18" fill="{FAINT}">Millions of points transformed each second, by one thread</text>',
    ]
    x = LEFT
    for label, color in SERIES.values():
        out.append(f'<line x1="{x}" x2="{x + 18}" y1="34" y2="34" stroke="{color}" stroke-width="2"/>')
        out.append(f'<text x="{x + 24}" y="38" fill="{INK}">{label}</text>')
        x += 24 + 7 * len(label) + 24
    for row, case in enumerate(CAMERAS):
        for column, way in enumerate(("forward", "inverse")):
            out += panel(times, case, way, LEFT + column * (PANEL_W + GAP_X), TOP + row * (PANEL_H + GAP_Y))
    middle = LEFT + PANEL_W + GAP_X / 2
    out.append(f'<text x="{middle}" y="{height - 8}" fill="{FAINT}" text-anchor="middle">Points in a call</text>')
    out.append("</svg>")
    pathlib.Path(args.figure).write_text("\n".join(out) + "\n")


# The values ------------------------------------------------------------------


def read_values(path, naxes):
    """Return the axes of a file of doubles, with no value as None."""
    data = array.array("d", path.read_bytes())
    n = len(data) // naxes
    return [[v if v == v and v != BAD else None for v in data[j * n : (j + 1) * n]] for j in range(naxes)]


def largest_difference(one, two, sky):
    """Return the largest distance between two lists of points."""
    largest, unmatched = 0.0, 0
    for a, b in zip(zip(*one), zip(*two)):
        if (None in a) != (None in b):
            unmatched += 1
        if None in a or None in b:
            continue
        if sky:
            dlon = math.remainder(a[0] - b[0], 2 * math.pi) * math.cos(a[1])
            distance = math.degrees(math.hypot(dlon, a[1] - b[1])) * 3600
        else:
            distance = math.dist(a, b)
        largest = max(largest, distance)
    return largest, unmatched


def values(args):
    """Compare the images' coordinates from each engine with the C library's."""
    pick = ["--only", args.only or ",".join(name for name, image in read_cases().items() if image)]
    engines = ["rust-nan", "js"] + [b[1] for b in js_builds(args) if b]
    with tempfile.TemporaryDirectory() as where:
        output(AST_BENCH, "engines", "--engine", "both", "--values", where, *pick)
        for build in js_builds(args):
            output("node", JS_BENCH, "--values", where, *pick, *build)
        print("| Case | Direction | " + " | ".join(f"{e} - c" for e in ["rust"] + engines) + " | js - rust-nan |")
        print("| --- | --- |" + " ---: |" * (len(engines) + 2))
        for case in pick[1].split(","):
            naxes = 3 if case == "cube" else 2
            for way, unit in (("forward", "arcsec"), ("inverse", "pixels")):
                got = {
                    e: read_values(pathlib.Path(where) / f"{case}-{way}-{e}.f64", naxes)
                    for e in ["c", "rust"] + engines
                }
                cells = []
                for one, two in [(e, "c") for e in ["rust"] + engines] + [("js", "rust-nan")]:
                    pair = (got[one], got[two])
                    if case == "cube" and way == "forward":
                        pair = tuple(axes[:2] for axes in pair)
                    largest, unmatched = largest_difference(*pair, way == "forward")
                    cells.append(f"{largest:.1e}" + (f" ({unmatched} unmatched)" if unmatched else ""))
                print(f"| {case} | {way}, {unit} | {' | '.join(cells)} |")


def main():
    """Read the command line and do what it says."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    one = commands.add_parser("time")
    one.add_argument("-o", "--output", required=True)
    one.add_argument("--runs", type=int, default=5)
    one.add_argument("--sides", default=SIDES)
    one.add_argument("--only")
    one.add_argument("--js", action="append", default=[], metavar="name=dir")
    one.set_defaults(run=time)
    one = commands.add_parser("tables")
    one.add_argument("times")
    one.set_defaults(run=tables)
    one = commands.add_parser("figure")
    one.add_argument("times")
    one.add_argument("figure")
    one.set_defaults(run=figure)
    one = commands.add_parser("values")
    one.add_argument("--only")
    one.add_argument("--js", action="append", default=[], metavar="name=dir")
    one.set_defaults(run=values)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()

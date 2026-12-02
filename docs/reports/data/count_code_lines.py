#!/usr/bin/env python3
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Count code lines (non-blank, non-comment) in C and Rust files.

For Rust, `#[cfg(test)]` modules are stripped so only production code is counted,
and a file that holds only tests (`tests.rs`, `*_tests.rs`, `test_inputs.rs`), which
its parent declares under `#[cfg(test)]`, is left out.
Strings containing comment markers are not special-cased, so this is an approximation.

Usage: count_code_lines.py <file or directory>...
Prints one line per argument and a total.
"""

import re
import sys
from pathlib import Path

TEST_ONLY_RUST = ("tests.rs", "test_inputs.rs")


def strip_comments(text: str) -> str:
    out = []
    i = 0
    n = len(text)
    in_str = None
    while i < n:
        c = text[i]
        if in_str:
            out.append(c)
            if c == "\\" and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if c == in_str:
                in_str = None
            i += 1
            continue
        if c in "\"'":
            # Rust lifetimes ('a) and char literals: treat ' as string only if closing quote nearby.
            if c == "'":
                m = re.match(r"'(\\.|[^'\\])'", text[i:])
                if m:
                    out.append(m.group(0))
                    i += len(m.group(0))
                    continue
                out.append(c)
                i += 1
                continue
            in_str = c
            out.append(c)
            i += 1
            continue
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                break
            i = j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            if j < 0:
                break
            # keep newlines so line structure survives
            out.append("\n" * text[i : j + 2].count("\n"))
            i = j + 2
            continue
        out.append(c)
        i += 1
    return "".join(out)


def strip_cfg_test(text: str) -> str:
    """Remove `#[cfg(test)]` items (mod tests { ... } blocks) from Rust source."""
    result = []
    i = 0
    n = len(text)
    while True:
        j = text.find("#[cfg(test)]", i)
        if j < 0:
            result.append(text[i:])
            break
        result.append(text[i:j])
        # find the opening brace or semicolon of the item that follows
        k = j
        depth = 0
        started = False
        while k < n:
            ch = text[k]
            if not started and ch == ";":
                k += 1
                break
            if ch == "{":
                depth += 1
                started = True
            elif ch == "}":
                depth -= 1
                if started and depth == 0:
                    k += 1
                    break
            k += 1
        i = k
    return "".join(result)


def count(path: Path) -> int:
    text = path.read_text(errors="replace")
    if path.suffix == ".rs":
        text = strip_cfg_test(text)
    text = strip_comments(text)
    return sum(1 for line in text.splitlines() if line.strip())


def main() -> None:
    total = 0
    for arg in sys.argv[1:]:
        p = Path(arg)
        files = (
            [p]
            if p.is_file()
            else sorted(q for q in p.rglob("*") if q.suffix in (".rs", ".c", ".h"))
        )
        files = [
            f
            for f in files
            if not (
                f.suffix == ".rs"
                and (f.name in TEST_ONLY_RUST or f.name.endswith("_tests.rs"))
            )
        ]
        sub = sum(count(f) for f in files)
        total += sub
        print(f"{sub}\t{arg}")
    print(f"{total}\tTOTAL")


if __name__ == "__main__":
    main()

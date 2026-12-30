#!/usr/bin/env python3
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Print the notes of one version from a changelog, for its GitHub release.

    tools/release_notes.py crates/starlink-ast/CHANGELOG.md 0.2.0

The changelogs have one sentence to a line, and GitHub shows each line break in
the notes of a release, so the lines of a paragraph or list item are joined.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

# A line that begins a block of its own rather than going on with the last.
_NEW_BLOCK = re.compile(r"\s*(?:[-*+]|\d+[.)])\s|#|\s*```|\s*\||\s*>")


def section(changelog: str, version: str) -> str:
    """Return the body of the section of ``version``.

    Raises
    ------
    ValueError
        If the changelog has no section for the version, or an empty one.
    """
    lines = changelog.splitlines()
    heading = re.compile(rf"## \[{re.escape(version)}\]")
    start = next((i for i, line in enumerate(lines) if heading.match(line)), None)
    if start is None:
        raise ValueError(f"there is no section for version {version}")
    end = next(
        (i for i, line in enumerate(lines[start + 1 :], start + 1) if line.startswith("## ")),
        len(lines),
    )
    # The link that the heading names is not part of the notes.
    link = f"[{version}]: "
    body = "\n".join(line for line in lines[start + 1 : end] if not line.startswith(link)).strip()
    if not body:
        raise ValueError(f"the section for version {version} is empty")
    return body


def join_lines(text: str) -> str:
    """Join the lines of each paragraph and list item of Markdown text."""
    out: list[str] = []
    fenced = False
    for line in text.splitlines():
        fence = line.lstrip().startswith("```")
        if (
            out
            and not fenced
            and out[-1].strip()
            and line.strip()
            and not out[-1].startswith("#")
            and not out[-1].lstrip().startswith("```")
            and not _NEW_BLOCK.match(line)
        ):
            out[-1] = f"{out[-1].rstrip()} {line.strip()}"
        else:
            out.append(line)
        fenced ^= fence
    return "\n".join(out)


def main(argv: list[str]) -> int:
    """Print the notes, or say why there are none."""
    if len(argv) != 3:
        print("usage: release_notes.py CHANGELOG.md VERSION", file=sys.stderr)
        return 2
    try:
        print(join_lines(section(Path(argv[1]).read_text(encoding="utf-8"), argv[2])))
    except ValueError as error:
        print(f"{argv[1]}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

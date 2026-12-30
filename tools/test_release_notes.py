# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

from pathlib import Path

import pytest

import release_notes as r

CHANGELOG = """# Changelog of a package

An introduction.

<!-- towncrier release notes start -->

## [0.10.0] - 2027-02-01

What the release
is about.

### New features

- An entry.
  Its second sentence:
  - one;
  - two,
    and more.
- Another.

```shell
one
two
```

[0.10.0]: https://example.org/0.10.0

## [0.1.0] - 2027-01-01

First.

[0.1.0]: https://example.org/0.1.0

## [0.0.1] - 2026-12-31

[0.0.1]: https://example.org/0.0.1
"""


def test_a_section_ends_at_the_next_heading_and_leaves_its_link_out():
    assert r.section(CHANGELOG, "0.1.0") == "First."


def test_the_lines_of_each_paragraph_and_item_are_joined():
    assert r.join_lines(r.section(CHANGELOG, "0.10.0")) == (
        "What the release is about.\n\n### New features\n\n"
        "- An entry. Its second sentence:\n  - one;\n  - two, and more.\n- Another.\n\n"
        "```shell\none\ntwo\n```"
    )


@pytest.mark.parametrize("version", ["0.10", "0x1.0", "1.0.0"])
def test_a_version_with_no_section_is_an_error(version):
    with pytest.raises(ValueError, match="no section"):
        r.section(CHANGELOG, version)


def test_an_empty_section_is_an_error():
    with pytest.raises(ValueError, match="empty"):
        r.section(CHANGELOG, "0.0.1")


def test_the_notes_of_a_published_version_are_found():
    changelog = Path(__file__).parent.parent / "crates/starlink-ast/CHANGELOG.md"
    notes = r.section(changelog.read_text(encoding="utf-8"), "0.2.0")
    assert notes.startswith("This release adds five classes")
    assert "0.1.0]" not in notes

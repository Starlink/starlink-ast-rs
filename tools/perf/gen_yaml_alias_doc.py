#!/usr/bin/env python3
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

"""Write an ASDF document whose reading repeats one large simplification.

The document is a GWCS `wcs` of `nsteps` steps between two-axis frames, each
step's transform an alias of the first: a `compose` of `units` repetitions of
a two-axis shift and a two-axis curved polynomial, inside `levels`
`concatenate`s of one transform each.
Each `concatenate` simplifies everything it holds, as C's ReadConcatenate
does, so a read simplifies the chain `levels` times for each step that
names it.

    gen_yaml_alias_doc.py <units> <levels> <nsteps> > doc.asdf

`gen_yaml_alias_doc.py 32 60 98` gives a 28.5 KB document within every
limit of the port's YamlChan.
"""
import sys

POLY = ("!transform/polynomial-1.2.0 {coefficients: !core/ndarray-1.0.0 "
        "{data: [0.0, 1.0, 1.0], datatype: float64, shape: [3]}}")
SHIFT = "!transform/shift-1.2.0 {offset: 1.0}"


def compose(items):
    return "!transform/compose-1.2.0 {forward: [" + ", ".join(items) + "]}"


def concatenate(items):
    return "!transform/concatenate-1.2.0 {forward: [" + ", ".join(items) + "]}"


FRAME = "!<tag:stsci.edu:gwcs/frame-1.0.0> {axes_names: [a0, a1], name: f}"
UNIT = [concatenate([SHIFT, SHIFT]), concatenate([POLY, POLY])]


def main():
    units, levels, nsteps = (int(a) for a in sys.argv[1:4])
    transform = compose(UNIT * units)
    for _ in range(levels):
        transform = concatenate([transform])
    out = ["#ASDF 1.0.0\n%YAML 1.1\n%TAG ! tag:stsci.edu:asdf/\n"
           "--- !core/asdf-1.1.0\n"
           "wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n  name: ''\n  steps:\n"]
    for i in range(nsteps):
        value = "&T " + transform if i == 0 else "*T"
        out.append(f"  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {FRAME}\n"
                   f"    transform: {value}\n")
    out.append(f"  - !<tag:stsci.edu:gwcs/step-1.0.0>\n    frame: {FRAME}\n"
               "    transform: null\n...\n")
    sys.stdout.write("".join(out))


if __name__ == "__main__":
    main()

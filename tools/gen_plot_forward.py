#!/usr/bin/env python3
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Generate crates/starlink-ast/src/plot/forward.rs and plot3d/forward.rs.

A Plot is a FrameSet in the C library, so every Frame and Mapping method of
a Plot does what the FrameSet's does, except the few that C's Plot class
overrides and those that copy or compare the object itself. A Plot3D is a
Plot in the C library, and does what the FrameSet of its Plot part does in
the same way; its Transform is the FrameSet's, not Plot's. This script reads
the `Frame` and `Mapping` trait definitions and writes a forwarding method to
the FrameSet for every trait method not in OWN_FRAME or OWN_MAPPING (and
their Plot3D counterparts), which `plot/mod.rs` and `plot3d/mod.rs`
implement by hand, or in INHERIT_MAPPING (INHERIT_MAPPING_3D for a Plot3D),
which keep the trait's default body.

Rerun it whenever either trait gains, loses or changes a method:

    python3 tools/gen_plot_forward.py

`plot_forwards_the_frameset_methods_c_inherits` in tests/test_plot.rs and
`plot3d_forwards_the_frameset_methods_c_inherits` in tests/test_plot3d.rs
fail when a generated file is out of date.
"""

import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATE = ROOT / "crates" / "starlink-ast" / "src"

# Methods a Plot implements itself, with the body each gets; plot/mod.rs
# holds the helpers they call. Its attribute strings held as a Mapping are
# those it has held as a Frame.
OWN_FRAME = {
    "snapshot": "self.plot_snapshot()",
    "equal": "self.frame_equal(other)",
    "cast": "self.plot_cast(other)",
    "frame_without_regions": "self.plot_frame_without_regions()",
    "simplify_frame": "self.plot_simplify_frame()",
    "as_frameset": "Some(&self.frameset)",
    "as_frameset_mut": "Some(&mut self.frameset)",
    "attr_class": '"Plot"',
    "attr_vset": "crate::attributes::frameset::frameset_vset(self, assignments, text)",
    "attr_clear_list": "crate::attributes::frameset::frameset_clear_list(self, names)",
    "attr_set": "crate::attributes::plot::plot_set(self, setting)",
    "attr_get": "crate::attributes::plot::plot_get(self, name)",
    "attr_test": "crate::attributes::plot::plot_test(self, name)",
    "attr_clear": "crate::attributes::plot::plot_clear(self, name)",
}
OWN_MAPPING = {
    "transform": "self.plot_transform(pts, forward)",
    "transform_into": "self.plot_transform_into(pts, forward, out)",
    "clone_box": "Box::new(self.clone())",
    "equal": "self.mapping_equal(other)",
    "simplified": "self.plot_simplified(gate)",
    "mapping_without_regions": "self.plot_mapping_without_regions()",
    "as_frameset": "Some(&self.frameset)",
    "map_attr_vset": "Frame::attr_vset(self, assignments, text)",
    "map_attr_set": "Frame::attr_set(self, setting)",
    "map_attr_get": "Frame::attr_get(self, name)",
    "map_attr_test": "Frame::attr_test(self, name)",
    "map_attr_clear_list": "Frame::attr_clear_list(self, names)",
    "map_attr_clear": "Frame::attr_clear(self, name)",
}

# Methods a Plot3D implements itself, with the body each gets; plot3d/mod.rs
# holds the helpers they call. Transform is not among them: a Plot3D
# transforms as its FrameSet does (plot3d.c Transform). Its attribute strings
# are plot3d.c's, which pass the Plot names to its Plot part. It gives no
# mutable FrameSet, and a search that
# selects one of its Frames does so through its own set_current and set_base,
# as frameset.c's FindFrame and ConvertX reach plot3d.c's SetCurrent through
# the vtab, so that the inner Plots follow the current Frame.
OWN_FRAME_3D = {
    "snapshot": "self.plot3d_snapshot()",
    "equal": "self.frame_equal(other)",
    "cast": "self.plot3d_cast(other)",
    "frame_without_regions": "self.plot3d_frame_without_regions()",
    "simplify_frame": "self.plot3d_simplify_frame()",
    "as_frameset": "Some(self.plot.frameset())",
    "as_frameset_mut": "None",
    "select_current_frame": "self.set_current(FrameRef::Index(iframe))",
    "select_base_frame": "self.set_base(FrameRef::Index(iframe))",
    "attr_class": '"Plot3D"',
    "attr_vset": "crate::attributes::plot3d::plot3d_vset(self, assignments, text)",
    "attr_clear_list": "crate::attributes::plot3d::plot3d_clear_list(self, names)",
    "attr_set": "crate::attributes::plot3d::plot3d_set(self, setting)",
    "attr_get": "crate::attributes::plot3d::plot3d_get(self, name)",
    "attr_test": "crate::attributes::plot3d::plot3d_test(self, name)",
    "attr_clear": "crate::attributes::plot3d::plot3d_clear(self, name)",
}
OWN_MAPPING_3D = {
    "clone_box": "Box::new(self.clone())",
    "equal": "self.mapping_equal(other)",
    "simplified": "self.plot3d_simplified(gate)",
    "mapping_without_regions": "self.plot3d_mapping_without_regions()",
    "as_frameset": "Some(self.plot.frameset())",
    "map_attr_vset": "Frame::attr_vset(self, assignments, text)",
    "map_attr_set": "Frame::attr_set(self, setting)",
    "map_attr_get": "Frame::attr_get(self, name)",
    "map_attr_test": "Frame::attr_test(self, name)",
    "map_attr_clear_list": "Frame::attr_clear_list(self, names)",
    "map_attr_clear": "Frame::attr_clear(self, name)",
}

# The hidden Frame and Mapping methods of the attribute-string layer, which
# exist only with the attribute-strings feature.
FEATURE_GATED = {
    "attr_class",
    "attr_vset",
    "attr_set",
    "attr_get",
    "attr_test",
    "attr_clear_list",
    "attr_clear",
    "attr_axis",
    "attr_axis_mut",
    "map_attr_vset",
    "map_attr_set",
    "map_attr_get",
    "map_attr_test",
    "map_attr_clear_list",
    "map_attr_clear",
}

# Methods a Plot inherits from the Mapping class rather than from FrameSet,
# which does not override them in C (frameset.c's vtab overrides only Rate,
# MapSplit, Simplify and Transform among Mapping's methods). Their default
# bodies transform through `self`, so on a Plot they reach the Plot's own
# transform, which normalises and clips, as mapping.c's versions reach
# Plot's Transform through astTransform.
INHERIT_MAPPING = {
    "tran1",
    "tran2",
    "transform_into_nan",
    "linear_approx",
    "quad_approx",
    "tran_grid",
    "map_box",
}

# As INHERIT_MAPPING, for a Plot3D: its transform is its FrameSet's, so the
# NaN entry is passed on to the FrameSet as the classical one is.
INHERIT_MAPPING_3D = INHERIT_MAPPING - {"transform_into_nan"}


def trait_body(path, header):
    text = path.read_text()
    start = text.index(header)
    brace = text.index("{", start)
    depth = 0
    for i in range(brace, len(text)):
        if text[i] == "{":
            depth += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return text[brace + 1 : i]
    raise SystemExit(f"unterminated trait {header}")


def split_top(s, sep=","):
    """Split at top-level separators, outside (), [], <> and {}."""
    out, depth, cur = [], 0, ""
    i = 0
    while i < len(s):
        c = s[i]
        if c in "([{<":
            depth += 1
        elif c in ")]}>" and not (c == ">" and i > 0 and s[i - 1] == "-"):
            depth -= 1
        if c == sep and depth == 0:
            out.append(cur)
            cur = ""
        else:
            cur += c
        i += 1
    if cur.strip():
        out.append(cur)
    return out


def methods(body):
    """Yield (name, generics, params, ret, where) for each `fn` at the
    trait's top level."""
    body = re.sub(r"//[^\n]*", "", body)
    i = 0
    depth = 0
    while i < len(body):
        c = body[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
        if depth == 0 and body.startswith("fn ", i) and (i == 0 or body[i - 1] in " \n"):
            m = re.match(r"fn\s+([a-z_0-9]+)\s*(<[^>]*>)?\s*\(", body[i:])
            name, generics = m.group(1), m.group(2) or ""
            j = i + m.end()
            pd = 1
            k = j
            while pd:
                if body[k] == "(":
                    pd += 1
                elif body[k] == ")":
                    pd -= 1
                k += 1
            params = body[j : k - 1]
            # The return type and where clause run to the first `;` or `{`
            # outside brackets: `[f64; 2]` holds a `;`.
            rest_end = k
            bd = 0
            while bd or body[rest_end] not in ";{":
                if body[rest_end] in "([<" and body[rest_end - 1 : rest_end + 1] != "->":
                    bd += 1
                elif body[rest_end] in ")]>" and body[rest_end - 1 : rest_end + 1] != "->":
                    bd -= 1
                rest_end += 1
            tail = body[k:rest_end]
            where = ""
            if "where" in tail:
                tail, where = tail.split("where", 1)
                where = "where " + where.strip()
            ret = tail.strip()
            yield name, generics, " ".join(params.split()), " ".join(ret.split()), " ".join(where.split())
            i = rest_end
            continue
        i += 1


def forward(trait, name, generics, params, ret, where, targets, body=None, wrap_mut=None):
    parts = [p.strip() for p in split_top(params) if p.strip()]
    receiver, args = parts[0], parts[1:]
    names = [a.split(":", 1)[0].strip().removeprefix("mut ") for a in args]
    target = targets[1] if "mut" in receiver else targets[0]
    if body is not None:
        # The trait may name an argument with a leading underscore.
        call = body
        parts = [receiver] + [
            a.strip().lstrip("_") if a.strip().startswith("_") else a.strip() for a in args
        ]
    else:
        call = f"{trait}::{name}({', '.join([target] + names)})"
        if wrap_mut and trait == "Frame" and "mut" in receiver and "&" not in ret and "'" not in ret:
            inner = f"{trait}::{name}({', '.join(['fs'] + names)})"
            wrap = wrap_mut[1] if is_attribute(name) else wrap_mut[0]
            if ret.startswith("-> AstResult<") and not names:
                call = f"{wrap}(<FrameSet as {trait}>::{name})"
            elif ret.startswith("-> AstResult<"):
                call = f"{wrap}(|fs| {inner})"
            elif not ret:
                call = f"let _ = {wrap}(|fs| {{\n            {inner};\n            Ok(())\n        }});"
        # A forwarded argument is only passed on, so a `mut` binding the
        # trait's default body needed is dropped.
        parts = [receiver] + [a.strip().removeprefix("mut ") for a in args]
    sig = f"fn {name}{generics}({', '.join(parts)})"
    if ret:
        sig += f" {ret}"
    if where:
        sig += f" {where}"
    gate = '    #[cfg(feature = "attribute-strings")]\n' if name in FEATURE_GATED else ""
    return f"{gate}    {sig} {{\n        {call}\n    }}\n"


# What each generated file is for: the type, the module it is in, the
# FrameSet it forwards to (shared and mutable), its own Frame and Mapping
# methods, the Mapping methods that keep the trait's default, and a note on
# what it is.
TARGETS = {
    "plot": (
        "Plot",
        ("&self.frameset", "&mut self.frameset"),
        OWN_FRAME,
        OWN_MAPPING,
        INHERIT_MAPPING,
        "// traits; do not edit. Every method a Plot does not implement itself\n"
        "// does what its FrameSet's does, as a C Plot inherits it.\n",
    ),
    "plot3d": (
        "Plot3D",
        ("self.plot.frameset()", "self.plot.frameset_mut()"),
        OWN_FRAME_3D,
        OWN_MAPPING_3D,
        INHERIT_MAPPING_3D,
        "// traits; do not edit. Every method a Plot3D does not implement\n"
        "// itself does what the FrameSet of its Plot part does, as a C Plot3D\n"
        "// inherits it; a Frame method that changes the FrameSet does so\n"
        "// through `with_plot_integrity`, which keeps the inner Plots in step\n"
        "// with any remapping of the current Frame.\n",
    ),
}

# The wrappers each type's changing Frame methods go through, if any: one
# for a method, and one for setting or clearing an attribute, which in C goes
# through the attribute strings and so through Plot3D's VSet (plot3d.c VSet,
# which updates the inner Plots afterwards).
WRAP_MUT = {
    "plot": None,
    "plot3d": ("self.with_plot_integrity", "self.with_plot_attribute"),
}

# Frame methods named set_ or clear_ that are not attributes of the C
# attribute strings, but protected methods C calls directly.
NOT_ATTRIBUTES = {"set_frame_flags", "set_active_unit"}


def is_attribute(name):
    """Whether a Frame method sets or clears an attribute."""
    return name.startswith(("set_", "clear_")) and name not in NOT_ATTRIBUTES


def generate(module):
    ty, targets, own_frame, own_mapping, inherit, note = TARGETS[module]
    frame = trait_body(CRATE / "frames" / "mod.rs", "pub trait Frame: ")
    mapping = trait_body(CRATE / "mappings" / "mod.rs", "pub trait Mapping: ")
    out = [
        "// Copyright 2026 Association of Universities for Research in Astronomy (AURA)\n",
        "// SPDX-License-Identifier: LGPL-3.0-or-later\n",
        "\n",
        "// Generated by tools/gen_plot_forward.py from the Frame and Mapping\n",
        note,
        "\n",
        "#![allow(unused_imports)]\n",
        "\n",
        f"use super::{ty};\n",
        "use crate::coords::{PointSet, Points, PointsMut};\n",
        "use crate::error::AstResult;\n",
        "use crate::frames::*;\n",
        "use crate::mappings::*;\n",
        "\n",
        f"impl Frame for {ty} {{\n",
    ]
    for name, generics, params, ret, where in methods(frame):
        if "Self: Sized" in where:
            continue
        out.append(
            forward(
                "Frame",
                name,
                generics,
                params,
                ret,
                where,
                targets,
                own_frame.get(name),
                WRAP_MUT[module],
            )
        )
    out.append(f"}}\n\nimpl Mapping for {ty} {{\n")
    for name, generics, params, ret, where in methods(mapping):
        if "Self: Sized" in where or name in inherit:
            continue
        out.append(
            forward("Mapping", name, generics, params, ret, where, targets, own_mapping.get(name))
        )
    out.append("}\n")
    return "".join(out)


def formatted(text):
    """The text as rustfmt formats it, as `cargo fmt` would leave it."""
    return subprocess.run(
        ["rustfmt", "--edition", "2024", "--emit", "stdout"],
        input=text,
        capture_output=True,
        text=True,
        check=True,
    ).stdout


def main():
    stale = False
    for module in TARGETS:
        path = CRATE / module / "forward.rs"
        text = formatted(generate(module))
        if "--check" in sys.argv:
            stale = stale or path.read_text() != text
        else:
            path.write_text(text)
    sys.exit(1 if stale else 0)


if __name__ == "__main__":
    main()

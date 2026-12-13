# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Check that what the C library writes through a YamlChan as ASDF loads in
Python's gwcs and astropy and transforms points as AST does.

For each PermMap shape that yaml_gwcs_probe.c builds, and for each Native file
named in NATIVE_CASES, the probe writes the Object as ASDF with the reference C
library and records what AST gives at a few points.
The document is then loaded with asdf, the gwcs WCS (or, for a Mapping, the
astropy model) is taken from it, and its forward and inverse transforms are
evaluated at the same points and compared with AST's.
A table of the outcomes is printed; the run is by hand, not part of a test.

    /path/to/python -I tools/oracle_fixtures/check_yamlchan_gwcs.py [--keep DIR]
    /path/to/python -I tools/oracle_fixtures/check_yamlchan_gwcs.py --load-all DIR

The Python needs asdf, asdf-astropy, astropy and gwcs.
AST_REFERENCE names a reference checkout other than reference/starlink-ast, and
AST_BUILD a build directory other than its build/.

A document is loaded as written, and, if that fails, again with a
"#ASDF_STANDARD 1.5.0" line, then a "#ASDF_STANDARD 1.6.0" line, inserted after
its first line: the C library writes no such line, so asdf takes the document
to follow version 1.0.0 of the standard, under which gwcs registers none of its
tags.
A FrameSet's document that still fails to load is evaluated through the
document of its Mapping alone, written as a bare transform.

--load-all loads every .asdf file in DIR, as written and with each standard
line, and lists each that fails with the first conversion error asdf reports.
"""

import argparse
import io
import math
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import warnings
from pathlib import Path

import asdf
import numpy as np
from asdf.exceptions import AsdfConversionWarning

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
REF = Path(os.environ.get("AST_REFERENCE", ROOT / "reference" / "starlink-ast"))
BUILD = Path(os.environ.get("AST_BUILD", REF / "build"))
# The ASDF standard versions tried, in turn, for a document that fails as written.
STANDARDS = (b"1.5.0", b"1.6.0")

# Native files of ordinary Objects, relative to the repository root.
NATIVE_CASES = [
    ("imaging_wcs", "crates/starlink-ast/tests/fixtures/yaml/imaging_wcs.native"),
    (
        "fitswcs_imaging",
        "crates/starlink-ast/tests/fixtures/yaml/fitswcs_imaging.native",
    ),
    (
        "fitswcs-handbuilt",
        "crates/starlink-ast/tests/yamlchan_write_oracle/inputs/tyc-fitswcs-handbuilt.native",
    ),
    (
        "polynomial-cross",
        "crates/starlink-ast/tests/fixtures/yaml/polynomial-cross.native",
    ),
    ("affine", "crates/starlink-ast/tests/fixtures/yaml/affine.native"),
    ("rotate3d", "crates/starlink-ast/tests/fixtures/yaml/rotate3d.native"),
    ("frame-ecliptic", "crates/starlink-ast/tests/fixtures/yaml/frame-ecliptic.native"),
    (
        "pixsky-wcsmap-hpx",
        "crates/starlink-ast/tests/yamlchan_write_oracle/inputs/pixsky-wcsmap-hpx.native",
    ),
    (
        "pixsky-wcsmap-xph",
        "crates/starlink-ast/tests/yamlchan_write_oracle/inputs/pixsky-wcsmap-xph.native",
    ),
    (
        "inverse-permmap",
        "crates/starlink-ast/tests/fixtures/yaml/inverse-permmap.native",
    ),
    ("fix-inputs", "crates/starlink-ast/tests/fixtures/yaml/fix-inputs.native"),
]


def build_probe(work):
    """Compile yaml_gwcs_probe.c against the reference build."""
    env = {
        k: v
        for k, v in os.environ.items()
        if k not in ("CC", "CFLAGS", "CPPFLAGS", "LDFLAGS")
    }
    if platform.system() == "Darwin":
        errlib = [f"-Wl,-force_load,{BUILD}/libast_err.a"]
        yaml = []
    else:
        errlib = ["-Wl,--whole-archive", "-last_err", "-Wl,--no-whole-archive"]
        yaml = ["-lyaml"]
    probe = work / "probe"
    cmd = [
        "cc", "-O0", "-g", f"-I{REF}/src", f"-I{BUILD}", "-o", str(probe),
        str(HERE / "yaml_gwcs_probe.c"), f"-L{BUILD}", "-last", "-last_pal",
        "-last_cminpack", *errlib, "-last_grf_2.0", "-last_grf_3.2", "-last_grf_5.6",
        "-last_grf3d", *yaml, "-lm", f"-Wl,-rpath,{BUILD}",
    ]  # fmt: skip
    subprocess.run(cmd, check=True, env=env)
    return probe


def open_document(path, standard):
    """Open an ASDF document, inserting a standard version line if asked.

    Return the tree, or raise RuntimeError naming the first conversion that
    failed: asdf only warns, leaving the node unconverted.
    """
    data = Path(path).read_bytes()
    if standard and b"#ASDF_STANDARD" not in data[:200]:
        data = data.replace(b"\n", b"\n#ASDF_STANDARD " + standard + b"\n", 1)
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        af = asdf.open(io.BytesIO(data), lazy_load=False, memmap=False)
        tree = af.tree
        obj = tree.get("wcs", tree.get("transform"))
        if obj is not None and hasattr(obj, "forward_transform"):
            obj.forward_transform
    # The core/asdf-1.1.0 tag of the root is one asdf 3 and later no longer
    # converts; nothing is lost.
    msgs = [
        str(w.message).splitlines()[0]
        for w in caught
        if issubclass(w.category, AsdfConversionWarning)
        and "core/asdf-1.1.0" not in str(w.message)
    ]
    if msgs:
        raise RuntimeError(msgs[0])
    if obj is None or isinstance(obj, asdf.tagged.Tagged) or isinstance(obj, dict):
        raise RuntimeError("no wcs or transform was converted")
    return obj


def model_of(obj):
    """The astropy model of a gwcs WCS or of a bare transform."""
    return obj.forward_transform if hasattr(obj, "forward_transform") else obj


def read_values(path):
    """Read the probe's .values file."""
    vals = {}
    for line in Path(path).read_text().splitlines():
        key, *rest = line.split()
        vals[key] = rest
    nin = int(vals["nin"][0])
    nout = int(vals["nout"][0])
    npoint = int(vals["npoint"][0])

    def arr(key, naxes):
        return np.array([float(v) for v in vals[key]]).reshape(naxes, npoint)

    out = {
        "nin": nin,
        "nout": nout,
        "indeg": [int(v) for v in vals["indeg"]],
        "outdeg": [int(v) for v in vals["outdeg"]],
        "in": arr("in", nin),
        "fwd": arr("fwd", nout),
        "invin": arr("invin", nout),
        "inv": None if vals["inv"] == ["none"] else arr("inv", nin),
    }
    return out


def max_diff(got, want, deg):
    """The largest difference between two arrays of axes, or None if a bad
    value in one is not bad in the other. Angles are compared modulo 360."""
    worst = 0.0
    for axis, (g, w) in enumerate(zip(got, want, strict=True)):
        for a, b in zip(np.atleast_1d(g), w, strict=True):
            if math.isnan(a) or math.isnan(b):
                if math.isnan(a) != math.isnan(b):
                    return None
                continue
            d = a - b
            if deg[axis]:
                d = (d + 180.0) % 360.0 - 180.0
            worst = max(worst, abs(d) / max(1.0, abs(b)))
    return worst


def to_model(axes, deg, radians):
    """Points in degrees on angle axes, in radians if the model takes them."""
    return [
        np.radians(a) if radians and d else a for a, d in zip(axes, deg, strict=True)
    ]


def from_model(axes, deg, radians):
    """A model's results, in degrees on angle axes."""
    return [
        np.degrees(a) if radians and d else a for a, d in zip(axes, deg, strict=True)
    ]


def evaluate(model, values, radians):
    """Compare the model's forward and inverse with AST's values.

    The transform of a FrameSet's Mapping, written alone, works in AST's
    units, radians on angle axes, so if "radians" is true the points are
    converted on their way in and out.
    """
    if (model.n_inputs, model.n_outputs) != (values["nin"], values["nout"]):
        msg = f"has {model.n_inputs} in, {model.n_outputs} out"
        return msg, msg
    out = model(*to_model(values["in"], values["indeg"], radians))
    out = [out] if values["nout"] == 1 else list(out)
    out = from_model(out, values["outdeg"], radians)
    fwd = max_diff(out, values["fwd"], values["outdeg"])
    fwd_text = (
        "bad differs" if fwd is None else ("ok" if fwd < 1e-9 else f"differs {fwd:.3g}")
    )
    if values["inv"] is None:
        inv_text = "AST has none"
    else:
        try:
            inverse = model.inverse
        except NotImplementedError as e:
            inv_text = f"none: {e}"
        else:
            back = inverse(*to_model(values["invin"], values["outdeg"], radians))
            back = [back] if values["nin"] == 1 else list(back)
            back = from_model(back, values["indeg"], radians)
            inv = max_diff(back, values["inv"], values["indeg"])
            inv_text = (
                "bad differs"
                if inv is None
                else ("ok" if inv < 1e-9 else f"differs {inv:.3g}")
            )
    return fwd_text, inv_text


def short(e):
    """One line of an exception, without the words asdf puts round every
    conversion failure."""
    text = str(e).splitlines()[0]
    text = text.replace("A node failed to convert with: ", "")
    text = text.replace(
        " is not recognized, converting to raw Python data structure", " not recognized"
    )
    if not isinstance(e, RuntimeError):
        text = f"{type(e).__name__}: {text}"
    return text[:140]


def check(probe, kind, arg, prefix):
    """Run one case; return the cells of its row of the table."""
    run = subprocess.run(
        [str(probe), kind, arg, str(prefix)], capture_output=True, text=True
    )
    if run.returncode != 0:
        return ["write failed: " + (run.stderr.strip() or f"exit {run.returncode}")] + [
            ""
        ] * 4
    doc = Path(str(prefix) + ".asdf")
    bare = Path(str(prefix) + ".bare.asdf")
    cells = []
    model = None
    source = ""
    try:
        model = model_of(open_document(doc, None))
    except Exception as e:
        cells.append(short(e))
    else:
        cells.append("loads")
        source = "document"
    errors = []
    for standard in STANDARDS:
        try:
            obj = open_document(doc, standard)
        except Exception as e:
            errors.append(f"{standard.decode()}: {short(e)}")
            continue
        errors.append(f"{standard.decode()}: loads")
        if model is None:
            model = model_of(obj)
            source = f"document + standard {standard.decode()}"
        break
    cells.append("; ".join(errors))
    if model is None and bare.exists():
        for standard in (None, *STANDARDS):
            try:
                model = model_of(open_document(bare, standard))
            except Exception as e:
                source = "bare transform: " + short(e)
                continue
            source = "bare transform" + (
                "" if standard is None else f" + standard {standard.decode()}"
            )
            break
    if model is None:
        return cells + [source or "nothing loads", "", ""]
    values = read_values(Path(str(prefix) + ".values"))
    try:
        fwd, inv = evaluate(model, values, source.startswith("bare"))
    except Exception as e:
        fwd, inv = short(e), ""
    return cells + [source, fwd, inv]


def load_all(directory):
    """Load every .asdf file in a directory; list those that fail."""
    paths = sorted(Path(directory).glob("*.asdf"))
    failed = 0
    for path in paths:
        try:
            open_document(path, None)
            continue
        except Exception as e:
            as_written = short(e)
        errors = []
        for standard in STANDARDS:
            try:
                open_document(path, standard)
            except Exception as e:
                errors.append(f"{standard.decode()}: {short(e)}")
            else:
                print(
                    f"{path.name} | loads only with standard {standard.decode()} ({as_written})"
                )
                break
        else:
            failed += 1
            print(f"{path.name} | " + "; ".join(errors))
    print(
        f"{len(paths)} documents, {failed} fail with every standard line",
        file=sys.stderr,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--keep", help="write the documents to this directory and keep them"
    )
    parser.add_argument(
        "--load-all", metavar="DIR", help="load every .asdf file in DIR"
    )
    args = parser.parse_args()

    if args.load_all:
        load_all(args.load_all)
        return

    work = Path(tempfile.mkdtemp())
    try:
        probe = build_probe(work)
        out = Path(args.keep) if args.keep else work
        out.mkdir(parents=True, exist_ok=True)
        shapes = subprocess.run(
            [str(probe), "--shapes"], capture_output=True, text=True, check=True
        )
        cases = [("permmap " + s, "permmap", s) for s in shapes.stdout.split()]
        cases += [(name, "native", str(ROOT / path)) for name, path in NATIVE_CASES]
        print(
            "| case | as written | with a standard line | evaluated from | forward | inverse |"
        )
        print("|---|---|---|---|---|---|")
        for label, kind, arg in cases:
            prefix = out / label.replace(" ", "-")
            print("| " + " | ".join([label, *check(probe, kind, arg, prefix)]) + " |")
    finally:
        shutil.rmtree(work)


if __name__ == "__main__":
    main()

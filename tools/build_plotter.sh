#!/usr/bin/env bash
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
#
# Builds the browser FITS plotter, target/plotter/fits-plotter.html: one file
# holding the page (web/plotter/), its Worker bundled with the starlink-ast
# package, its WebGL view, the examples and the package's WebAssembly, so it
# opens from file:// with nothing else.
#
#   tools/build_plotter.sh [--reuse-package] [--test]
#
#   --reuse-package  use js/dist as tools/build_js.sh last left it, rather
#                    than build the package first
#   --test           run the page's Node tests, web/plotter/test/, afterwards
#
# Needs what tools/build_js.sh needs, esbuild from `npm ci` in js/, and
# python3. The Worker bundle and the examples are also left in
# target/plotter/ for the tests.

set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

reuse=0
test=0
for arg in "$@"; do
  case "$arg" in
    --reuse-package) reuse=1 ;;
    --test) test=1 ;;
    *) echo "usage: $0 [--reuse-package] [--test]" >&2; exit 2 ;;
  esac
done

if [ "$reuse" = 0 ]; then
  tools/build_js.sh
elif [ ! -f js/dist/index.js ] || [ ! -f js/dist/wasm/ast_js_bg.wasm ]; then
  echo "js/dist holds no package: run tools/build_js.sh" >&2
  exit 1
fi

esbuild=js/node_modules/.bin/esbuild
if [ ! -x "$esbuild" ]; then
  echo "esbuild is not installed: run npm ci in js/" >&2
  exit 1
fi

out=target/plotter
mkdir -p "$out"

# The Worker as one classic script, its imports of starlink-ast taken from
# the package just built. The package reads import.meta.url only for the
# default location of its module, which the Worker never asks for: it is
# given the module. A warning fails the build, since it means the bundle may
# not run as written.
if ! log=$("$esbuild" web/plotter/worker.js --bundle --format=iife \
  --alias:starlink-ast=./js/dist/index.js --define:import.meta.url=undefined \
  --log-level=warning --outfile="$out/worker.bundle.js" 2>&1) || [ -n "$log" ]; then
  echo "$log" >&2
  echo "build_plotter: esbuild failed or warned" >&2
  exit 1
fi

# The WebGL view as a classic script defining the global PlotterWebGL, which
# the page's script uses.
if ! log=$("$esbuild" web/plotter/webgl.js --bundle --format=iife --global-name=PlotterWebGL \
  --log-level=warning --outfile="$out/webgl.bundle.js" 2>&1) || [ -n "$log" ]; then
  echo "$log" >&2
  echo "build_plotter: esbuild failed or warned" >&2
  exit 1
fi
# The examples as a JSON array of {name, settings, version, header}, read from
# examples.txt as the C probe reads it.
python3 - web/plotter/examples.txt "$out/examples.json" <<'EOF'
import json
import sys

examples = []
with open(sys.argv[1], encoding="utf-8") as f:
    for line in f.read().splitlines():
        if line.startswith("== "):
            examples.append(
                {"name": line[3:].strip(), "settings": "", "version": " ", "header": ""}
            )
        elif not examples:
            continue
        elif line.startswith("-- settings:"):
            value = line[len("-- settings:"):]
            examples[-1]["settings"] = value[1:] if value.startswith(" ") else value
        elif line.startswith("-- version:"):
            value = line[len("-- version:"):].lstrip()
            examples[-1]["version"] = value[0] if value else " "
        else:
            examples[-1]["header"] += line + "\n"
with open(sys.argv[2], "w", encoding="utf-8") as f:
    json.dump(examples, f, ensure_ascii=False)
EOF

# The page with each marker replaced by its file. The Worker's script and the
# examples go in as JSON with every < escaped, so nothing in them can end or
# change the script element they sit in; text that would close the script or
# style element it sits in is refused, since it cannot be escaped without
# changing what it means.
python3 - "$out" <<'EOF'
import base64
import json
import pathlib
import sys

out = pathlib.Path(sys.argv[1])
web = pathlib.Path("web/plotter")


def safe(name, text, element):
    if f"</{element}" in text.lower():
        sys.exit(f"build_plotter: {name} contains </{element}")
    return text


def literal(value):
    return json.dumps(value, ensure_ascii=False).replace("<", "\\u003c")


examples = json.loads((out / "examples.json").read_text(encoding="utf-8"))
parts = {
    "/*@PLOTTER_CSS@*/": safe("plotter.css", (web / "plotter.css").read_text(encoding="utf-8"), "style"),
    "/*@WORKER_BUNDLE@*/": literal((out / "worker.bundle.js").read_text(encoding="utf-8")),
    "/*@EXAMPLES@*/": literal(examples),
    "/*@WASM@*/": base64.b64encode(pathlib.Path("js/dist/wasm/ast_js_bg.wasm").read_bytes()).decode(),
    "/*@WEBGL_JS@*/": safe("webgl.js", (out / "webgl.bundle.js").read_text(encoding="utf-8"), "script"),
    "/*@PLOTTER_JS@*/": safe("plotter.js", (web / "plotter.js").read_text(encoding="utf-8"), "script"),
}
page = (web / "index.html").read_text(encoding="utf-8")
for marker, text in parts.items():
    if page.count(marker) != 1:
        sys.exit(f"build_plotter: index.html must hold {marker} once")
    page = page.replace(marker, text)
(out / "fits-plotter.html").write_text(page, encoding="utf-8")
print(f"wrote {out / 'fits-plotter.html'} ({len(page.encode()) // 1024} KiB)")
EOF

if [ "$test" = 1 ]; then
  node --test 'web/plotter/test/*.test.mjs'
fi

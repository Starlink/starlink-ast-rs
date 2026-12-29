// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Times the cases of crates/ast-bench/engines.txt through the package, as
// `ast-bench engines` times them in Rust and C, and prints the same lines:
// case, direction, points in a call, engine, and seconds per call.
//
//   node js/bench/engines.mjs [--only name,...] [--sides S,...] [--reps R]
//                             [--package dir] [--engine name] [--values dir]
//
// --package gives a build other than js/dist, and --engine its name in the
// output in place of "js". --values times nothing: it writes the results of a
// 256 by 256 grid, as `ast-bench engines --values` does, which has to write
// its own there first. Run it after tools/build_js.sh.

import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const { values: options } = parseArgs({
  options: {
    only: { type: "string" },
    sides: { type: "string", default: "1,16,256" },
    reps: { type: "string", default: "1" },
    package: { type: "string" },
    engine: { type: "string", default: "js" },
    values: { type: "string" },
  },
});

const root = fileURLToPath(new URL("../../", import.meta.url));
const dist = options.package === undefined ? join(root, "js/dist") : resolve(options.package);
const ast = await import(pathToFileURL(join(dist, "index.js")).href);
ast.initSync(readFileSync(join(dist, "wasm/ast_js_bg.wasm")));

// The shortest a timed batch may be, in milliseconds.
const MIN_BATCH = 10;
// How long each transform runs before it is timed, in milliseconds, so that
// the engine's optimizing compiler has replaced the code it starts with.
const WARM_UP = 300;
const WARM_UP_SIDE = 64;
const VALUES_SIDE = 256;

function readCases() {
  const only = options.only?.split(",");
  return readFileSync(join(root, "crates/ast-bench/engines.txt"), "utf8")
    .split("\n")
    .filter((line) => line.trim() !== "" && !line.startsWith("#"))
    .map((line) => {
      const [name, kind, file, ranges, way] = line.trim().split(/\s+/);
      return {
        name,
        image: kind === "image",
        file: join(root, "crates", file),
        ranges: ranges.split(",").map((range) => range.split(":").map(Number)),
        forward: way === "forward",
      };
    })
    .filter(({ name }) => only === undefined || only.includes(name));
}

function load({ file, image }) {
  const text = readFileSync(file, "utf8");
  let object;
  if (file.endsWith(".head")) {
    const chan = new ast.FitsChan();
    chan.putCards(text.split("\n").filter((line) => line !== ""));
    object = chan.read();
    chan.free();
  } else {
    object = ast.fromNative(text);
  }
  if (!image) {
    return object;
  }
  const map = object.mapping("base", "current");
  const simple = map.simplify();
  map.free();
  object.free();
  return simple;
}

// A grid over the first two ranges, the first varying fastest, with any other
// axis at the middle of its range: one array per axis.
function grid(ranges, side) {
  return ranges.map(([lo, hi], axis) =>
    Float64Array.from({ length: side * side }, (_, i) => {
      const along =
        axis === 0 ? (i % side) + 0.5 : axis === 1 ? Math.floor(i / side) + 0.5 : 0.5 * side;
      return lo + ((hi - lo) * along) / side;
    }),
  );
}

// The points with a value on every axis.
function goodPoints(axes) {
  const n = axes[0].length;
  const good = new Uint8Array(n).fill(1);
  let count = n;
  for (let i = 0; i < n; i++) {
    if (!axes.every((axis) => Number.isFinite(axis[i]))) {
      good[i] = 0;
      count--;
    }
  }
  return count === n ? axes : axes.map((axis) => axis.filter((_, i) => good[i] === 1));
}

function newArrays(naxes, n) {
  return Array.from({ length: naxes }, () => new Float64Array(n));
}

function timeBatch(ncall, call) {
  const start = performance.now();
  for (let i = 0; i < ncall; i++) {
    call();
  }
  return performance.now() - start;
}

function time(name, dir, n, call) {
  let ncall = 1;
  while (timeBatch(ncall, call) < MIN_BATCH && ncall < 1 << 20) {
    ncall *= 2;
  }
  for (let rep = 0; rep < Number(options.reps); rep++) {
    const seconds = timeBatch(ncall, call) / ncall / 1000;
    console.log([name, dir, n, options.engine, seconds.toExponential()].join("\t"));
  }
}

function warmUp(call) {
  const start = performance.now();
  while (performance.now() - start < WARM_UP) {
    call();
  }
}

function direction(map, forward) {
  return forward
    ? { dir: "forward", nin: map.nin, nout: map.nout }
    : { dir: "inverse", nin: map.nout, nout: map.nin };
}

function timeCase(entry) {
  const map = load(entry);
  if (entry.image) {
    const read = () => load(entry).free();
    warmUp(read);
    time(entry.name, "load", 1, read);
  }
  const ways = [entry.forward, !entry.forward];
  let inputs = grid(entry.ranges, WARM_UP_SIDE);
  for (const forward of ways) {
    const outputs = newArrays(direction(map, forward).nout, inputs[0].length);
    warmUp(() => map.tran(inputs, forward, outputs));
    inputs = goodPoints(outputs);
  }
  for (const side of options.sides.split(",").map(Number)) {
    inputs = grid(entry.ranges, side);
    for (const forward of ways) {
      const { dir, nout } = direction(map, forward);
      const n = inputs[0].length;
      const outputs = newArrays(nout, n);
      time(entry.name, dir, n, () => map.tran(inputs, forward, outputs));
      inputs = goodPoints(outputs);
    }
  }
  map.free();
}

function writeValues(entry) {
  const map = load(entry);
  let inputs = grid(entry.ranges, VALUES_SIDE);
  for (const forward of [entry.forward, !entry.forward]) {
    const { dir, nout } = direction(map, forward);
    const stem = join(options.values, `${entry.name}-${dir}`);
    const outputs = map.tran(inputs, forward);
    writeFileSync(`${stem}-${options.engine}.f64`, Buffer.concat(outputs.map((a) => Buffer.from(a.buffer))));
    // The other direction starts from the port's results, as every engine's does.
    const bytes = readFileSync(`${stem}-rust.f64`);
    const n = bytes.length / 8 / nout;
    const all = new Float64Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length));
    const axes = Array.from({ length: nout }, (_, j) =>
      all.slice(j * n, (j + 1) * n).map((v) => (v === -Number.MAX_VALUE ? NaN : v)),
    );
    inputs = goodPoints(axes);
  }
  map.free();
}

for (const entry of readCases()) {
  if (options.values === undefined) {
    timeCase(entry);
  } else {
    writeValues(entry);
  }
}

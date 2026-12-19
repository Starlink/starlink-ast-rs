// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The readout path's microbenchmark: what a viewer does on every mouse move,
// tranPoint into a reused output array and then formatPoint, through a
// FrameSet read from a FITS header.
//
//   node js/bench/readout.mjs [tsv]
//
// prints the time per readout, and with a path appends the run as a row of
// that TSV file, writing its header first when the file is new. Run it after
// tools/build_js.sh.

import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { cpus, release, type } from "node:os";

import { FitsChan, FrameSet, initSync } from "../dist/index.js";

const root = new URL("../../", import.meta.url);
const FIXTURE = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head";
const WARM_UP = 100_000;
const ITERATIONS = 1_000_000;

initSync(readFileSync(new URL("js/dist/wasm/ast_js_bg.wasm", root)));

const chan = new FitsChan();
chan.putCards(
  readFileSync(new URL(FIXTURE, root), "utf8")
    .split("\n")
    .filter((line) => line !== ""),
);
const wcs = chan.read();
if (!(wcs instanceof FrameSet)) {
  throw new Error(`${FIXTURE} gives no FrameSet`);
}

const pixel = new Float64Array(2);
const world = new Float64Array(wcs.nout);
let characters = 0;

// The pixel moves on every call, over the 100 by 100 image, so that no
// branch or cache sees one point repeated.
function readout(i) {
  pixel[0] = 1 + (i % 100);
  pixel[1] = 1 + ((i * 7) % 100);
  wcs.tranPoint(pixel, true, world);
  for (const text of wcs.formatPoint(world)) {
    characters += text.length;
  }
}

for (let i = 0; i < WARM_UP; i++) {
  readout(i);
}
const start = process.hrtime.bigint();
for (let i = 0; i < ITERATIONS; i++) {
  readout(i);
}
const nanoseconds = Number(process.hrtime.bigint() - start) / ITERATIONS;
if (characters === 0) {
  throw new Error("the readouts formatted nothing");
}

console.log(
  `readout: ${nanoseconds.toFixed(1)} ns (tranPoint with out, then formatPoint; ${ITERATIONS} calls; Node ${process.version})`,
);

const tsv = process.argv[2];
if (tsv !== undefined) {
  const machine = `${cpus()[0].model}; ${type()} ${release()}`;
  if (!existsSync(tsv)) {
    let commit = "unknown";
    try {
      commit = execFileSync("git", ["rev-parse", "--short", "HEAD"], { encoding: "utf8" }).trim();
    } catch {
      // Outside a git checkout the commit stays unknown.
    }
    appendFileSync(
      tsv,
      [
        `# tree: ${commit}; js/bench/readout.mjs: tranPoint with out, then formatPoint, through a FrameSet read from ${FIXTURE}`,
        `# ${WARM_UP} calls to warm up, then ${ITERATIONS} timed; the pixel moves on every call`,
        "date\tmachine\tnode\titerations\tns_per_readout",
        "",
      ].join("\n"),
    );
  }
  const date = new Date().toISOString().slice(0, 10);
  appendFileSync(tsv, `${date}\t${machine}\t${process.version}\t${ITERATIONS}\t${nanoseconds.toFixed(1)}\n`);
}

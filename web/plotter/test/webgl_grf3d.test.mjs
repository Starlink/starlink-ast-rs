// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The page's collecting 3-D backend. Measuring text as LogGrf3d does, it
// leads the cube's grid to make the calls LogGrf3d logs for the same grid,
// and what it collects is what those calls drew.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { FitsChan, Plot3D, initSync } from "../../../js/dist/index.js";
import { CollectingGrf3D } from "../webgl_grf3d.js";

const root = new URL("../../../", import.meta.url);
initSync(readFileSync(new URL("js/dist/wasm/ast_js_bg.wasm", root)));

/** The text of a file, by its path from the repository root. */
function repoText(path) {
  return readFileSync(new URL(path, root), "utf8");
}

// The cube as js/test/plot3d.test.mjs and crates/ast-js/tests/expected_plot.rs
// draw it.
const CUBE = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/skyspec3d.head";
const GRAPHBOX = [0, 0, 0, 1, 1, 1];
const BASEBOX = [0.5, 0.5, 0.5, 100.5, 100.5, 100.5];

/** The cube's Plot3D. */
function cubePlot() {
  const chan = new FitsChan();
  chan.putCards(repoText(CUBE).split("\n").filter((card) => card !== ""));
  return new Plot3D(chan.read(), GRAPHBOX, BASEBOX);
}

const encoder = new TextEncoder();

/**
 * LogGrf3d's character model, in character heights: an ascent of one per
 * unit of text size, a descent of a fifth of that, and 0.6 of the ascent
 * for each byte of the text.
 */
function logGrf3dMeasure(text, size) {
  return {
    width: encoder.encode(text).length * size * 0.6,
    ascent: 1.0 * size,
    descent: 0.2 * size,
  };
}

// LogGrf3d's character height at its default scale: 4 mm on a page of
// 200 mm per world unit.
const LOG_GRF3D_CHAR_HEIGHT = 4 / 200;

/**
 * `value` as C's printf prints it with `%.<digits>f`: exactly rounded, a tie
 * to even, and a minus sign on a negative zero. Ties are found exactly for
 * the single-precision values the log prints.
 */
function printf(value, digits) {
  const sign = value < 0 || Object.is(value, -0) ? "-" : "";
  const magnitude = Math.abs(value);
  const scaled = magnitude * 10 ** digits;
  const whole = Math.floor(scaled);
  if (scaled - whole === 0.5 && whole % 2 === 0) {
    // toFixed rounds a tie away from zero.
    return sign + (whole / 10 ** digits).toFixed(digits);
  }
  return sign + magnitude.toFixed(digits);
}

const f3 = (v) => printf(v, 3);
const triple = (v) => `(${f3(v[0])},${f3(v[1])},${f3(v[2])})`;
const points = (x, y, z) => Array.from(x, (_, i) => ` (${f3(x[i])},${f3(y[i])},${f3(z[i])})`).join("");

/**
 * A Grf3D that passes each call to `inner` and logs it as LogGrf3d does,
 * with what `inner` returned.
 */
class LoggingGrf3D {
  constructor(inner) {
    this.inner = inner;
    this.log = [];
    this.lines = [];
    this.texts = [];
  }

  line(x, y, z) {
    this.log.push(`G3DLine n=${x.length}${points(x, y, z)}`);
    this.lines.push([Array.from(x), Array.from(y), Array.from(z)]);
    this.inner.line(x, y, z);
  }

  mark(x, y, z, type, norm) {
    this.log.push(`G3DMark type=${type} norm=${triple(norm)} n=${x.length}${points(x, y, z)}`);
    this.inner.mark(x, y, z, type, norm);
  }

  text(text, ref, just, up, norm) {
    this.log.push(`G3DText "${text}" ref=${triple(ref)} just=${just} up=${triple(up)} norm=${triple(norm)}`);
    this.texts.push({ text, ref, just, up, norm });
    this.inner.text(text, ref, just, up, norm);
  }

  textExtent(text, ref, just, up, norm) {
    const box = this.inner.textExtent(text, ref, just, up, norm);
    const corner = (i) => triple([box.x[i], box.y[i], box.z[i]]);
    this.log.push(
      `G3DTxExt "${text}" ref=${triple(ref)} just=${just} ` +
        `box=${corner(0)}-${corner(1)}-${corner(2)}-${corner(3)} bl=${triple(box.baseline)}`,
    );
    return box;
  }

  charHeight() {
    const height = this.inner.charHeight();
    this.log.push(`G3DQch ch=${printf(height, 6)}`);
    return height;
  }

  attr(attr, value, prim) {
    const old = this.inner.attr(attr, value, prim);
    if (value !== undefined && value !== -Number.MAX_VALUE) {
      this.log.push(`G3DAttr ${attr.toUpperCase()}=${printf(value, 4)} prim=${prim.toUpperCase()}`);
    }
    return old;
  }

  cap(cap, value) {
    return this.inner.cap(cap, value);
  }

  flush() {
    this.log.push("G3DFlush");
    this.inner.flush();
  }
}

/** The cube's grid drawn through the page's backend, logged. */
function drawnCube() {
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_CHAR_HEIGHT);
  const logged = new LoggingGrf3D(grf);
  cubePlot().grid(logged);
  return { grf, logged };
}

test("the page's 3-D backend lays text out as LogGrf3d does", () => {
  const { logged } = drawnCube();
  const expected = repoText("js/test/expected/plot/cube.log3d");
  assert.equal(`${logged.log.join("\n")}\n`, expected);
});

test("the page's 3-D backend collects what the grid drew", () => {
  const { grf, logged } = drawnCube();
  const result = grf.result();

  // Each polyline as its segments, end to end, in the default colour.
  const segments = [];
  for (const [x, y, z] of logged.lines) {
    for (let i = 1; i < x.length; i++) {
      segments.push(x[i - 1], y[i - 1], z[i - 1], x[i], y[i], z[i]);
    }
  }
  assert.ok(result.lines instanceof Float32Array);
  assert.deepEqual(Array.from(result.lines), segments);
  assert.ok(result.lineColours instanceof Float32Array);
  assert.deepEqual(Array.from(result.lineColours), Array(segments.length / 3).fill(1));
  assert.equal(result.marks.positions.length, 0);

  // Each text with its arguments, its attributes and the box textExtent
  // gives for it.
  assert.equal(result.texts.length, logged.texts.length);
  const measure = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_CHAR_HEIGHT);
  result.texts.forEach((item, i) => {
    const { text, ref, just, up, norm } = logged.texts[i];
    assert.deepEqual(
      { text: item.text, ref: item.ref, just: item.just, up: item.up, norm: item.norm },
      { text, ref, just, up, norm },
    );
    assert.equal(item.size, 1);
    assert.equal(item.colour, 1);
    assert.deepEqual(item.box, measure.textExtent(text, ref, just, up, norm));
  });
});

test("the page's 3-D backend keeps attributes per primitive", () => {
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_CHAR_HEIGHT);
  assert.equal(grf.attr("colour", 3, "line"), 1);
  assert.equal(grf.attr("colour", undefined, "line"), 3);
  assert.equal(grf.attr("colour", -Number.MAX_VALUE, "line"), 3);
  assert.equal(grf.attr("colour", undefined, "text"), 1);
  grf.attr("size", 2, "text");
  assert.equal(grf.charHeight(), Math.fround(2 * LOG_GRF3D_CHAR_HEIGHT));
  grf.line(Float32Array.of(0, 1), Float32Array.of(0, 0), Float32Array.of(0, 0));
  grf.mark(Float32Array.of(0.5), Float32Array.of(0.25), Float32Array.of(0), 3, [0, 0, 1]);
  grf.text("", [0, 0, 0], "CC", [0, 1, 0], [0, 0, 1]);
  const result = grf.result();
  assert.deepEqual(Array.from(result.lineColours), [3, 3]);
  assert.deepEqual(Array.from(result.marks.positions), [0.5, 0.25, 0]);
  assert.deepEqual(Array.from(result.marks.norms), [0, 0, 1]);
  assert.deepEqual(Array.from(result.marks.types), [3]);
  assert.deepEqual(result.texts, []);
});

test("an empty text has an empty box and a text plane needs a normal", () => {
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_CHAR_HEIGHT);
  assert.deepEqual(grf.textExtent("", [1, 2, 3], "CC", [0, 0, 0], [0, 0, 0]), {
    x: [0, 0, 0, 0],
    y: [0, 0, 0, 0],
    z: [0, 0, 0, 0],
    baseline: [0, 0, 0],
  });
  assert.throws(() => grf.textExtent("x", [0, 0, 0], "CC", [0, 1, 0], [0, 0, 0]), /Zero length normal vector/);
  assert.throws(() => grf.textExtent("x", [0, 0, 0], "CC", [0, 0, 1], [0, 0, 1]), /parallel to the normal/);
});

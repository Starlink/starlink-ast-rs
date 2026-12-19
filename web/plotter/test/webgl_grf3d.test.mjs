// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The page's collecting 3-D backend. Measuring text as LogGrf3d does, it
// leads the cube's grid to make the calls LogGrf3d logs for the same grid,
// and what it collects is what those calls drew. The Worker sends what it
// collects from the grid it last plotted.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { FitsChan, Orbit, Plot3D, initSync, legibleScale } from "../../../js/dist/index.js";
import { CollectingGrf3D } from "../webgl_grf3d.js";
import { fontContext, measureEms } from "../webgl.js";
import { example, startWorker } from "./harness.mjs";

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

// LogGrf3d's character height at a text size of 1, and its default scale.
const LOG_GRF3D_MM = 4;
const LOG_GRF3D_MM_PER_WORLD = 200;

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
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_MM, LOG_GRF3D_MM_PER_WORLD);
  const logged = new LoggingGrf3D(grf);
  cubePlot().grid(logged);
  return { grf, logged };
}

test("the page's 3-D backend lays text out as LogGrf3d does", () => {
  const { logged } = drawnCube();
  const expected = repoText("js/test/expected/plot/cube.log3d");
  assert.equal(`${logged.log.join("\n")}\n`, expected);
});

test("the page's 3-D backend measures text as LogGrf3d does, to the bit, at any size and scale", () => {
  const cases = repoText("js/test/expected/plot/text3d.json")
    .split("\n")
    .filter((line) => line !== "")
    .map((line) => JSON.parse(line));
  for (const c of cases) {
    const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_MM, c.scale);
    grf.attr("size", c.size, "text");
    const where = `${c.text} at size ${c.size} and ${c.scale} mm per world unit`;
    assert.equal(grf.charHeight(), c.charHeight, `the character height of ${where}`);
    assert.deepEqual({ ...grf.textExtent(c.text, c.ref, c.just, c.up, c.norm) }, c.box, `the box of ${where}`);
  }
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

  // Each text with its arguments, its attributes, and its boxes: its own,
  // then those C's 3-D backends draw it in seen from behind (its baseline
  // reversed), upside down (its baseline and up reversed) and both (its up
  // reversed), each with the justification that keeps it in its place, and
  // a bottom justification drawn on the baseline. Reversing an axis is
  // reversing the up vector or the normal textExtent is given, to the sign
  // of a zero, which JSON drops.
  assert.equal(result.texts.length, logged.texts.length);
  const measure = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_MM, LOG_GRF3D_MM_PER_WORLD);
  const negate = (v) => v.map((c) => -c);
  const swapHorizontal = (j) => j[0] + ({ L: "R", R: "L" }[j[1]] ?? j[1]);
  const swapVertical = (j) => ({ B: "T", M: "T", T: "M" }[j[0]] ?? j[0]) + j[1];
  const drawn = (j) => (j[0] === "M" ? "B" : j[0]) + j[1];
  result.texts.forEach((item, i) => {
    const { text, ref, just, up, norm } = logged.texts[i];
    assert.deepEqual(
      { text: item.text, ref: item.ref, just: item.just, up: item.up, norm: item.norm },
      { text, ref, just, up, norm },
    );
    assert.equal(item.size, 1);
    assert.equal(item.colour, 1);
    assert.deepEqual(item.boxes[0], measure.textExtent(text, ref, drawn(just), up, norm));
    assert.equal(
      JSON.stringify(item.boxes),
      JSON.stringify([
        measure.textExtent(text, ref, drawn(just), up, norm),
        measure.textExtent(text, ref, drawn(swapHorizontal(just)), up, negate(norm)),
        measure.textExtent(text, ref, drawn(swapHorizontal(swapVertical(just))), negate(up), norm),
        measure.textExtent(text, ref, drawn(swapVertical(just)), negate(up), negate(norm)),
      ]),
    );
  });
});

test("a text justified at its bottom is drawn on its baseline, as the SVG view draws it", () => {
  // As the cube's frequency label: justified "MC" outside the tick labels,
  // its up vector pointing away from them.
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_MM, LOG_GRF3D_MM_PER_WORLD);
  const [ref, up, norm] = [[-0.12, 0, 0.5], [-1, 0, 0], [0, -1, 0]];
  grf.text("Frequency (Hz)", ref, "MC", up, norm);
  const [item] = grf.result().texts;
  assert.deepEqual(item.boxes[0], grf.textExtent("Frequency (Hz)", ref, "BC", up, norm));
  // Whichever way it is turned, the text stays on the side of its reference
  // point away from the tick labels: no more than its descent on the other.
  const descent = Math.fround(0.2 * (LOG_GRF3D_MM / LOG_GRF3D_MM_PER_WORLD));
  for (const [i, box] of item.boxes.entries()) {
    assert.ok(Math.max(...box.x) <= ref[0] + descent + 1e-7, `box ${i} reaches x = ${Math.max(...box.x)}`);
  }
});

test("the page's 3-D backend keeps attributes per primitive", () => {
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_MM, LOG_GRF3D_MM_PER_WORLD);
  assert.equal(grf.attr("colour", 3, "line"), 1);
  assert.equal(grf.attr("colour", undefined, "line"), 3);
  assert.equal(grf.attr("colour", -Number.MAX_VALUE, "line"), 3);
  assert.equal(grf.attr("colour", undefined, "text"), 1);
  grf.attr("size", 2, "text");
  assert.equal(grf.charHeight(), Math.fround((LOG_GRF3D_MM * 2) / LOG_GRF3D_MM_PER_WORLD));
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
  const grf = new CollectingGrf3D(logGrf3dMeasure, LOG_GRF3D_MM, LOG_GRF3D_MM_PER_WORLD);
  assert.deepEqual(grf.textExtent("", [1, 2, 3], "CC", [0, 0, 0], [0, 0, 0]), {
    x: [0, 0, 0, 0],
    y: [0, 0, 0, 0],
    z: [0, 0, 0, 0],
    baseline: [0, 0, 0],
  });
  assert.throws(() => grf.textExtent("x", [0, 0, 0], "CC", [0, 1, 0], [0, 0, 0]), /Zero length normal vector/);
  assert.throws(() => grf.textExtent("x", [0, 0, 0], "CC", [0, 0, 1], [0, 0, 1]), /parallel to the normal/);
});

/**
 * An OffscreenCanvas whose 2-D context measures text in the font size set
 * on it, by LogGrf3d's character model.
 */
class MeasuringCanvas {
  getContext() {
    return {
      font: "",
      measureText(text) {
        const px = parseFloat(this.font);
        return {
          width: encoder.encode(text).length * px * 0.6,
          fontBoundingBoxAscent: px,
          fontBoundingBoxDescent: 0.2 * px,
        };
      },
    };
  }
}

test("the Worker sends the geometry of the 3-D grid it plotted", async () => {
  const worker = startWorker({ OffscreenCanvas: MeasuringCanvas });
  const none = await worker.webgl();
  assert.equal(none.error, "no 3-D scene has been plotted");
  assert.equal(none.geometry, undefined);

  const e = example("CUBE");
  const plotted = await worker.plot(e.header, e.settings, "", 600, 600, e.version, true);
  assert.equal(plotted.is3d, true);
  const { geometry } = await worker.webgl();

  // The cube's grid as the page's backend collects it in the unit cube,
  // with text as high as the recorded scene's.
  const chan = new FitsChan();
  chan.putCards(e.header.split("\n").filter((card) => card !== ""));
  const dims = [1, 2, 3].map((i) => {
    chan.clear("Card");
    return chan.getFitsI(`NAXIS${i}`);
  });
  chan.clear("Card");
  const frameSet = chan.read();
  const plot = new Plot3D(frameSet, [0, 0, 0, 1, 1, 1], [0.5, 0.5, 0.5, ...dims.map((n) => n + 0.5)]);
  plot.set(e.settings);
  const auto = Orbit.auto([0, 0, 0], [1, 1, 1]);
  const context = fontContext(new MeasuringCanvas());
  const measure = (text, size) => {
    const m = measureEms(context, text);
    return { width: m.width * size, ascent: m.ascent * size, descent: m.descent * size };
  };
  const grf = new CollectingGrf3D(measure, 4, legibleScale(auto.window));
  plot.grid(grf);
  const expected = grf.result();
  assert.ok(expected.texts.length > 0);
  assert.deepEqual(geometry, {
    ...expected,
    window: [auto.window.x1, auto.window.x2, auto.window.y1, auto.window.y2],
    center: auto.center,
    distance: auto.orbit.distance,
  });
});

test("a Worker that cannot measure text says so", async () => {
  // A browser whose Workers have no OffscreenCanvas.
  const worker = startWorker();
  const e = example("CUBE");
  assert.equal((await worker.plot(e.header, e.settings, "", 600, 600, e.version, true)).is3d, true);
  const reply = await worker.webgl();
  assert.equal(reply.internal, undefined);
  assert.equal(reply.geometry, undefined);
  assert.match(reply.error, /OffscreenCanvas/);
  assert.equal(reply.unsupported, true);
});

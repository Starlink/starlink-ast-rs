// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// CanvasGrf: a Plot drawn on a canvas 2-D context, here a recording stand-in,
// in pixels with y running up from the bottom edge.

import { test } from "node:test";
import assert from "node:assert/strict";

import { CanvasGrf, FitsChan, Plot as PackagePlot } from "../dist/index.js";
import { FakeContext2D } from "./fake_context.mjs";
import { assertReadmeFunction, headerCards } from "./helpers.mjs";

/** The graphics box of every Plot the README's plotGrid makes. */
const graphboxes = [];

/** The package's Plot, recording its graphics box. */
function Plot(frame, graphbox, basebox, options) {
  graphboxes.push(graphbox);
  return new PackagePlot(frame, graphbox, basebox, options);
}

const AITOFF = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/aitoff.head";
const BASEBOX = [10, -10, 300, 280];
const SETTINGS = "Grid=1,tickall=0,border=1,tol=0.001";

/** The aitoff case's Plot, drawing in pixels on a 600 by 600 canvas. */
function aitoffPlot() {
  const chan = new FitsChan();
  chan.putCards(headerCards(AITOFF));
  return new PackagePlot(chan.read(), [60, 60, 540, 540], BASEBOX, SETTINGS);
}

/** The value property `name` had when the first call of `method` was made. */
function setBefore(context, name, method) {
  let value;
  for (const call of context.calls) {
    if (call[0] === `set ${name}`) {
      value = call[1];
    } else if (call[0] === method) {
      return value;
    }
  }
  assert.fail(`no ${method}`);
}

test("a grid on a canvas draws lines and labels", () => {
  const context = new FakeContext2D(600, 600);
  aitoffPlot().grid(new CanvasGrf(context));
  assert.ok(context.named("stroke").length >= 1);
  assert.ok(context.named("fillText").length >= 1);
  for (const [x, y] of [...context.named("moveTo"), ...context.named("lineTo")]) {
    assert.ok(x >= 0 && x <= 600 && y >= 0 && y <= 600, `${x}, ${y}`);
  }
});

test("y runs up", () => {
  const context = new FakeContext2D(600, 600);
  new CanvasGrf(context).line(Float32Array.of(0, 0), Float32Array.of(0, 100));
  assert.deepEqual(context.named("moveTo"), [[0, 600]]);
  assert.deepEqual(context.named("lineTo"), [[0, 500]]);
});

test("fewer than two points draw no line", () => {
  const context = new FakeContext2D(600, 600);
  new CanvasGrf(context).line(Float32Array.of(5), Float32Array.of(5));
  assert.deepEqual(context.named("stroke"), []);
});

test("the context's transform is left as it was", () => {
  const context = new FakeContext2D(600, 600);
  aitoffPlot().grid(new CanvasGrf(context));
  let depth = 0;
  for (const [name] of context.calls) {
    depth += name === "save" ? 1 : name === "restore" ? -1 : 0;
    assert.ok(depth >= 0, "a restore with no save");
    assert.ok(!["setTransform", "resetTransform", "transform"].includes(name), name);
    if (["translate", "rotate", "scale"].includes(name)) {
      assert.ok(depth > 0, `${name} outside save and restore`);
    }
  }
  assert.equal(depth, 0);
});

test("colour and font come from the lists", () => {
  const context = new FakeContext2D(600, 600);
  const grf = new CanvasGrf(context, { colours: ["c0", "c1", "c2"], fonts: ["f0", "f1", "f2"], fontSize: 10 });
  assert.equal(grf.attr("colour", 2, "line"), 1);
  assert.equal(grf.attr("colour", undefined, "line"), 2);
  grf.line(Float32Array.of(0, 1), Float32Array.of(0, 1));
  assert.equal(setBefore(context, "strokeStyle", "stroke"), "c2");

  const text = new FakeContext2D(600, 600);
  const textGrf = new CanvasGrf(text, { colours: ["c0", "c1", "c2"], fonts: ["f0", "f1", "f2"], fontSize: 10 });
  textGrf.attr("font", 2, "text");
  textGrf.attr("size", 1.5, "text");
  textGrf.text("a", 10, 10, "BL", 0, 1);
  assert.equal(setBefore(text, "font", "fillText"), "15px f2");
  assert.equal(setBefore(text, "fillStyle", "fillText"), "c1");
});

test("an index outside a list takes its entry 1, as PGPLOT does", () => {
  const context = new FakeContext2D(600, 600);
  const grf = new CanvasGrf(context, { colours: ["c0", "c1", "c2"] });
  grf.attr("colour", 7, "line");
  grf.line(Float32Array.of(0, 1), Float32Array.of(0, 1));
  assert.equal(setBefore(context, "strokeStyle", "stroke"), "c1");
});

test("the default colours are PGPLOT's on a white page", () => {
  const context = new FakeContext2D(600, 600);
  const grf = new CanvasGrf(context);
  grf.line(Float32Array.of(0, 1), Float32Array.of(0, 1));
  assert.equal(setBefore(context, "strokeStyle", "stroke"), "#000000");
  grf.fillPolygon(Float32Array.of(0, 1, 1), Float32Array.of(0, 0, 1));
  assert.equal(context.named("set fillStyle").at(-1)[0], "#ffffff");
});

test("line styles are dash patterns", () => {
  const context = new FakeContext2D(600, 600);
  const grf = new CanvasGrf(context);
  const dashes = [];
  for (const style of [1, 2, 3, 4, 5]) {
    grf.attr("style", style, "line");
    grf.line(Float32Array.of(0, 1), Float32Array.of(0, 1));
    dashes.push(context.named("setLineDash").at(-1)[0]);
  }
  assert.deepEqual(dashes[0], []);
  for (const dash of dashes.slice(1)) {
    assert.ok(dash.length >= 2 && dash.length % 2 === 0, String(dash));
  }
  assert.equal(new Set(dashes.map(String)).size, 5);
});

test("text and textExtent agree", () => {
  const context = new FakeContext2D(600, 600);
  const grf = new CanvasGrf(context);
  // Baseline-left, upright: 7 px a character along x, the descent below the
  // reference point and the ascent above it.
  assert.deepEqual(grf.textExtent("abc", 100, 100, "BL", 0, 1), {
    x: [100, 121, 121, 100],
    y: [97, 97, 110, 110],
  });
  grf.text("abc", 100, 100, "BL", 0, 1);
  assert.deepEqual(context.named("translate"), [[100, 500]]);
  assert.deepEqual(context.named("fillText"), [["abc", 0, 0]]);
  assert.equal(setBefore(context, "textAlign", "fillText"), "left");
  assert.equal(setBefore(context, "textBaseline", "fillText"), "alphabetic");

  // Centred and reading up the page: the baseline runs along +y, and the
  // text's up direction along -x.
  const box = grf.textExtent("abcd", 200, 300, "CC", -1, 0);
  assert.deepEqual(box, { x: [206.5, 206.5, 193.5, 193.5], y: [286, 314, 314, 286] });
  grf.text("abcd", 200, 300, "CC", -1, 0);
  // The baseline lies (ascent - descent) / 2 below the middle along up.
  const [[bx, by]] = context.named("translate").slice(-1);
  assert.deepEqual([bx, 600 - by], [200 + 3.5, 286]);
  assert.deepEqual(context.named("rotate").at(-1), [-Math.PI / 2]);

  // Bottom, with mjust: the reference point is under the descenders.
  assert.deepEqual(grf.textExtent("a", 0, 0, "ML", 0, 1).y, [0, 0, 13, 13]);
  // Top-right.
  assert.deepEqual(grf.textExtent("a", 0, 0, "TR", 0, 1), { x: [-7, 0, 0, -7], y: [-13, -13, 0, 0] });
});

test("the empty text's box is at zero", () => {
  const grf = new CanvasGrf(new FakeContext2D(600, 600));
  assert.deepEqual(grf.textExtent("", 10, 10, "CC", 0, 1), { x: [0, 0, 0, 0], y: [0, 0, 0, 0] });
});

test("a zero up vector is a RangeError", () => {
  const grf = new CanvasGrf(new FakeContext2D(600, 600));
  assert.throws(() => grf.textExtent("a", 0, 0, "CC", 0, 0), RangeError);
  assert.throws(() => grf.text("a", 0, 0, "CC", 0, 0), RangeError);
});

test("the character height is the font's ascent and descent", () => {
  const grf = new CanvasGrf(new FakeContext2D(600, 600));
  assert.deepEqual(grf.charHeight(), [13, 13]);
  assert.deepEqual(grf.scales(), [1, 1]);
});

test("without the font's metrics, text is an em high and a quarter em deep", () => {
  // As a browser without fontBoundingBoxAscent and fontBoundingBoxDescent
  // measures: the width only.
  class WidthOnly extends FakeContext2D {
    measureText(text) {
      return { width: super.measureText(text).width };
    }
  }
  const grf = new CanvasGrf(new WidthOnly(600, 600));
  // The default font size, 14 pixels.
  assert.deepEqual(grf.charHeight(), [17.5, 17.5]);
  assert.deepEqual(grf.textExtent("abc", 100, 100, "BL", 0, 1), {
    x: [100, 121, 121, 100],
    y: [96.5, 96.5, 114, 114],
  });
  grf.attr("size", 2, "text");
  assert.deepEqual(grf.charHeight(), [35, 35]);
});

test("markers are glyphs centred on each point", () => {
  const context = new FakeContext2D(600, 600);
  const grf = new CanvasGrf(context, { markers: ["m0", "m1", "m2"] });
  grf.mark(Float32Array.of(10, 20), Float32Array.of(30, 40), 2);
  assert.deepEqual(context.named("fillText"), [
    ["m2", 10, 570],
    ["m2", 20, 560],
  ]);
  assert.equal(setBefore(context, "textAlign", "fillText"), "center");
  assert.equal(setBefore(context, "textBaseline", "fillText"), "middle");
});

test("unknown capabilities are false", () => {
  const grf = new CanvasGrf(new FakeContext2D(600, 600));
  assert.equal(grf.cap("future", 0), false);
  assert.equal(grf.cap("escapes", 1), false);
  for (const cap of ["scales", "mjust", "unicode"]) {
    assert.equal(grf.cap(cap, 0), true, cap);
  }
});

// The README's plotGrid, CARTA's grid over the package, less its types;
// "the README's plotGrid is the one tested" holds the two together.
function plotGrid(fs, x1, x2, y1, y2,
                  width, height, pad, options, grf) {
  const nx = x2 - x1, ny = y2 - y1;
  const gx1 = pad.left, gx2 = width - pad.right, gy1 = pad.bottom, gy2 = height - pad.top;
  const scale = Math.min((gx2 - gx1) / nx, (gy2 - gy1) / ny);
  const cx = (gx1 + gx2) / 2, cy = (gy1 + gy2) / 2;
  using plot = new Plot(fs, [cx - nx * scale / 2, cy - ny * scale / 2, cx + nx * scale / 2, cy + ny * scale / 2],
                        [x1, y1, x2, y2], options);
  plot.grid(grf);
}

test("CARTA's plotGrid draws a labelled grid", () => {
  const chan = new FitsChan();
  chan.putCards(headerCards("crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head"));
  const context = new FakeContext2D(800, 600);
  graphboxes.length = 0;
  const pad = { left: 50, right: 50, top: 50, bottom: 50 };
  plotGrid(chan.read(), 0.5, 600.5, 0.5, 500.5, 800, 600, pad, "Grid=1", new CanvasGrf(context));
  assert.deepEqual(graphboxes, [[100, 50, 700, 550]]);
  assert.ok(context.named("stroke").length >= 1);
  assert.ok(context.named("fillText").length >= 4);
});

test("the README's plotGrid is the one tested", () => {
  assertReadmeFunction(plotGrid);
});

/** A CanvasGrf in graphics coordinates 0 to 1 on a 600 by 400 canvas, and its context. */
function unitSquareGrf() {
  const context = new FakeContext2D(600, 400);
  return { context, grf: new CanvasGrf(context, { unitSquare: true }) };
}

test("with unitSquare, graphics coordinates 0 to 1 span the canvas", () => {
  let { context, grf } = unitSquareGrf();
  grf.line(Float32Array.of(0, 1), Float32Array.of(0, 1));
  assert.deepEqual(context.named("moveTo"), [[0, 400]]);
  assert.deepEqual(context.named("lineTo"), [[600, 0]]);

  ({ context, grf } = unitSquareGrf());
  grf.mark(Float32Array.of(0.5), Float32Array.of(0.25), 2);
  assert.deepEqual(context.named("fillText"), [["+", 300, 300]]);

  ({ context, grf } = unitSquareGrf());
  grf.fillPolygon(Float32Array.of(0, 1, 1), Float32Array.of(0, 0, 1));
  assert.deepEqual(context.named("moveTo"), [[0, 400]]);
  assert.deepEqual(context.named("lineTo"), [[600, 400], [600, 0]]);
});

test("with unitSquare, a text box is in graphics coordinates", () => {
  const { context, grf } = unitSquareGrf();
  // 7 pixels a character, 10 above the baseline and 3 below it.
  assert.deepEqual(grf.textExtent("abc", 0.5, 0.5, "BL", 0, 1), {
    x: [300 / 600, 321 / 600, 321 / 600, 300 / 600],
    y: [197 / 400, 197 / 400, 210 / 400, 210 / 400],
  });
  grf.text("abc", 0.5, 0.5, "BL", 0, 1);
  assert.deepEqual(context.named("translate"), [[300, 200]]);
  assert.deepEqual(context.named("rotate"), []);
});

test("with unitSquare, an up vector is a direction on the canvas", () => {
  // A scene's projection hands its up vectors over in page pixels.
  const { context, grf } = unitSquareGrf();
  grf.text("abc", 0.5, 0.5, "BL", 1, 1);
  assert.deepEqual(context.named("rotate"), [[Math.PI / 4]]);
});

test("with unitSquare, the character height is in graphics coordinates", () => {
  const { grf } = unitSquareGrf();
  assert.deepEqual(grf.charHeight(), [13 / 600, 13 / 400]);
  assert.deepEqual(grf.scales(), [1, 1]);
});

test("a Plot in graphics coordinates 0 to 1 draws across the canvas with unitSquare", () => {
  const chan = new FitsChan();
  chan.putCards(headerCards(AITOFF));
  const { context, grf } = unitSquareGrf();
  new PackagePlot(chan.read(), [0.1, 0.1, 0.9, 0.9], BASEBOX, SETTINGS).grid(grf);
  const points = [...context.named("moveTo"), ...context.named("lineTo")];
  for (const [x, y] of points) {
    assert.ok(x >= 0 && x <= 600 && y >= 0 && y <= 400, `${x}, ${y}`);
  }
  const xs = context.named("lineTo").map(([x]) => x);
  assert.ok(Math.max(...xs) - Math.min(...xs) > 300);
});

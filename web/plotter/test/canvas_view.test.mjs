// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The Worker's `canvas` request: the grid last plotted, drawn through the
// package's CanvasGrf on an OffscreenCanvas, here a recording stand-in, and
// sent as a bitmap of device pixels.

import { test } from "node:test";
import assert from "node:assert/strict";

import { FakeContext2D } from "../../../js/test/fake_context.mjs";
import { example, startWorker } from "./harness.mjs";

/** An OffscreenCanvas whose 2-D context records what is drawn, as its bitmap does. */
class FakeOffscreenCanvas {
  constructor(width, height) {
    this.width = width;
    this.height = height;
    this.context = new FakeContext2D(width, height);
    this.context.canvas = this;
  }

  getContext(kind) {
    return kind === "2d" ? this.context : null;
  }

  transferToImageBitmap() {
    return { width: this.width, height: this.height, calls: this.context.calls };
  }
}

/** A Worker that can draw on a canvas. */
function canvasWorker() {
  return startWorker({ OffscreenCanvas: FakeOffscreenCanvas });
}

/** The calls of one name in a bitmap's drawing, each as its arguments. */
function named(bitmap, name) {
  return bitmap.calls.filter((call) => call[0] === name).map((call) => call.slice(1));
}

/** The points lines are drawn through. */
function points(bitmap) {
  return [...named(bitmap, "moveTo"), ...named(bitmap, "lineTo")];
}

/** Plots the example named `name` at 600 by 600 pixels, as the page does. */
async function plotted(worker, name) {
  const e = example(name);
  const reply = await worker.plot(e.header, e.settings, "", 600, 600, e.version, true);
  assert.equal(reply.svgError, undefined);
  return reply;
}

test("the Worker draws a 2-D grid on a canvas where the SVG draws it", async () => {
  const worker = canvasWorker();
  assert.equal((await plotted(worker, "AITOFF")).is3d, false);
  const reply = await worker.canvas(600, 600, 2, NaN, NaN, 1, 0);
  assert.equal(reply.error, undefined);
  assert.equal(reply.width, 600);
  assert.equal(reply.height, 600);
  const { bitmap } = reply;
  assert.equal(bitmap.width, 1200);
  assert.equal(bitmap.height, 1200);
  assert.deepEqual(bitmap.calls.slice(0, 2), [
    ["set fillStyle", "#000000"],
    ["fillRect", 0, 0, 1200, 1200],
  ]);
  // Characters 1/40 of the shorter side high, at two device pixels a pixel.
  assert.equal(bitmap.calls.find((call) => call[0] === "set font")[1], "30px sans-serif");
  // Inside the square four character heights in from each edge, as the SVG
  // view's equal-aspect layout puts the graphics box.
  for (const [x, y] of points(bitmap)) {
    assert.ok(x >= 120 && x <= 1080 && y >= 120 && y <= 1080, `${x}, ${y}`);
  }
  assert.ok(named(bitmap, "fillText").length > 0);
});

test("each text is drawn over its box filled black, as the SVG view clears it", async () => {
  const worker = canvasWorker();
  await plotted(worker, "AITOFF");
  const { bitmap } = await worker.canvas(600, 600, 2, NaN, NaN, 1, 0);
  let fillStyle;
  let filled = false;
  let texts = 0;
  for (const [name, value] of bitmap.calls) {
    if (name === "set fillStyle") {
      fillStyle = value;
    } else if (name === "fill") {
      assert.equal(fillStyle, "#000000");
      filled = true;
    } else if (name === "fillText") {
      assert.ok(filled, `text ${texts} is drawn over no filled box`);
      filled = false;
      texts++;
    }
  }
  assert.ok(texts > 0);
});

test("the Worker projects a 3-D grid onto a canvas from the view asked for", async () => {
  const worker = canvasWorker();
  assert.equal((await plotted(worker, "CUBE")).is3d, true);
  const reply = await worker.canvas(600, 600, 2, 30, 20, 1, 1);
  assert.equal(reply.error, undefined);
  assert.ok(reply.width <= 600 && reply.height <= 600);
  assert.ok(reply.width === 600 || reply.height === 600);
  const { bitmap } = reply;
  assert.equal(bitmap.width, Math.round(reply.width * 2));
  assert.equal(bitmap.height, Math.round(reply.height * 2));
  for (const [x, y] of points(bitmap)) {
    assert.ok(x >= 0 && x <= bitmap.width && y >= 0 && y <= bitmap.height, `${x}, ${y}`);
  }
  const turned = await worker.canvas(600, 600, 2, 60, 20, 1, 1);
  assert.notDeepEqual(named(turned.bitmap, "lineTo"), named(bitmap, "lineTo"));
});

test("a fractional pixel ratio rounds the canvas, not the box", async () => {
  const worker = canvasWorker();
  await plotted(worker, "AITOFF");
  const reply = await worker.canvas(601, 600, 1.5, NaN, NaN, 1, 0);
  assert.equal(reply.width, 601);
  assert.equal(reply.height, 600);
  assert.equal(reply.bitmap.width, 902);
  assert.equal(reply.bitmap.height, 900);
});

test("a Worker with no OffscreenCanvas cannot draw on a canvas", async () => {
  const worker = startWorker();
  await plotted(worker, "AITOFF");
  const reply = await worker.canvas(600, 600, 2, NaN, NaN, 1, 0);
  assert.match(reply.error, /OffscreenCanvas/);
  assert.equal(reply.unsupported, true);
  assert.equal(reply.bitmap, undefined);
});

test("a view edge-on to a text's face is an error in Canvas, as in SVG", async () => {
  const worker = canvasWorker();
  await plotted(worker, "CUBE");
  // Seen edge-on and orthographically, a label has no up direction.
  const svg = await worker.project(0, 0, 1, false, 600, 600, true);
  assert.match(svg.error ?? "", /up-vector/);
  const reply = await worker.canvas(600, 600, 2, 0, 0, 1, 0);
  assert.equal(reply.internal, undefined);
  assert.equal(reply.unsupported, undefined);
  assert.match(reply.error ?? "", /up vector \(0, 0\) has no direction/);
  // The Worker still draws.
  assert.equal((await worker.canvas(600, 600, 2, 30, 20, 1, 0)).error, undefined);
});

test("a canvas before any grid is an error the browser is not blamed for", async () => {
  const reply = await canvasWorker().canvas(600, 600, 2, NaN, NaN, 1, 0);
  assert.equal(reply.error, "no grid has been plotted");
  assert.equal(reply.unsupported, undefined);
});

test("a 2-D grid has no 3-D scene to project", async () => {
  const worker = canvasWorker();
  await plotted(worker, "CUBE");
  await plotted(worker, "AITOFF");
  assert.equal((await worker.project(30, 20, 1, 1, 600, 600, true)).error, "no 3-D scene has been plotted");
  assert.equal((await worker.webgl()).error, "no 3-D scene has been plotted");
});

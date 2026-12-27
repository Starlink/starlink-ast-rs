// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Transforms: NaN for a bad value, output arrays, shapes, and a FrameSet whose
// pixel and world axes differ in number.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FitsChan, Mapping } from "../dist/index.js";
import { assertPoints, expected, f64, headerCards, plain, pointOf } from "./helpers.mjs";

function readHeader(path) {
  const chan = new FitsChan();
  chan.putCards(headerCards(path));
  return chan.read();
}

test("NaN in gives NaN out, and every other value is the library's", () => {
  const shear = expected("pixel-shear");
  const frameSet = readHeader(shear.fixture);
  const last = shear.inputs[0].length - 1;
  assert.ok(Number.isNaN(shear.inputs[0][last]));
  const out = frameSet.tran(shear.inputs);
  assert.ok(out.every((axis) => Number.isNaN(axis[last])));
  assertPoints(out, shear.forward, shear.ulps);
});

test("a PermMap takes two arrays forward and three inverse", () => {
  const perm = Mapping.perm([1, 2], [1, 2, -1], [7]);
  assert.equal(perm.nin, 2);
  assert.equal(perm.nout, 3);
  assert.deepEqual(plain(perm.tran(f64([1, 2], [3, 4]))), [
    [1, 2],
    [3, 4],
    [7, 7],
  ]);
  assert.deepEqual(plain(perm.tran(f64([1, 2], [3, 4], [5, 6]), false)), [
    [1, 2],
    [3, 4],
  ]);

  const forward = f64([0, 0], [0, 0], [0, 0]);
  assert.deepEqual(plain(perm.tran(f64([1, 2], [3, 4]), true, forward)), plain(forward));
  assert.deepEqual(plain(forward), [
    [1, 2],
    [3, 4],
    [7, 7],
  ]);
  const inverse = f64([0, 0], [0, 0]);
  perm.tran(f64([1, 2], [3, 4], [5, 6]), false, inverse);
  assert.deepEqual(plain(inverse), [
    [1, 2],
    [3, 4],
  ]);
});

test("tran returns the output arrays it was given", () => {
  const outputs = f64([0, 0], [0, 0]);
  const result = Mapping.zoom(2, 2.5).tran(f64([1, 2], [3, 4]), true, outputs);
  assert.equal(result.length, 2);
  assert.equal(result[0], outputs[0]);
  assert.equal(result[1], outputs[1]);
});

test("tranPoint returns out when it is given, and a new array otherwise", () => {
  const perm = Mapping.perm([1, 2], [1, 2, -1], [7]);
  const out = new Float64Array(3);
  assert.equal(perm.tranPoint([1, 2], true, out), out);
  assert.deepEqual(Array.from(out), [1, 2, 7]);
  const point = perm.tranPoint([1, NaN]);
  assert.ok(Array.isArray(point));
  assert.deepEqual(point, [1, NaN, 7]);
  assert.deepEqual(perm.tranPoint([1, 2, 3], false), [1, 2]);
});

test("an output array may also be an input array", () => {
  const a = new Float64Array([1, 2]);
  const b = new Float64Array([3, 4]);
  Mapping.zoom(2, 2.5).tran([a, b], true, [b, a]);
  assert.deepEqual(Array.from(a), [7.5, 10]);
  assert.deepEqual(Array.from(b), [2.5, 5]);
});

test("zero-length arrays transform to zero-length arrays", () => {
  assert.deepEqual(plain(Mapping.zoom(2, 2.5).tran(f64([], []))), [[], []]);
  const perm = Mapping.perm([1, 2], [1, 2, -1], [7.5]);
  assert.deepEqual(plain(perm.tran(f64([], []))), [[], [], []]);
  assert.deepEqual(plain(perm.tran(f64([], [], []), false)), [[], []]);
  const outputs = f64([], [], []);
  const result = perm.tran(f64([], []), true, outputs);
  assert.equal(result.length, 3);
  result.forEach((axis, i) => assert.equal(axis, outputs[i]));
  assert.throws(() => perm.tran(f64([], [], [])), RangeError);
  assert.throws(() => perm.tran(f64([], []), true, f64([], [])), RangeError);
});

test("a wrong number of arrays or values is a RangeError, and a plain array a TypeError", () => {
  const zoom = Mapping.zoom(2, 2.5);
  assert.throws(() => zoom.tran(f64([1])), RangeError);
  assert.throws(() => zoom.tran(f64([1, 2], [1])), RangeError);
  assert.throws(() => zoom.tran(f64([1], [1]), true, f64([0])), RangeError);
  assert.throws(() => zoom.tran(f64([1, 2], [1, 2]), true, f64([0], [0])), RangeError);
  assert.throws(() => zoom.tran(f64([1, 2], [1, 2]), true, f64([0, 0, 0], [0, 0, 0])), RangeError);
  assert.throws(() => zoom.tranPoint([1]), RangeError);
  assert.throws(() => zoom.tranPoint([1, 2], true, new Float64Array(1)), RangeError);
  assert.throws(() => zoom.tran([[1], [2]]), TypeError);
});

test("a direction the Mapping does not define throws the library's error", () => {
  const notMonotonic = Mapping.lut([0, 1, 0.5], 1, 1);
  const missing = (e) => e instanceof AstError && e.code === "AST__TRNND";
  assert.throws(() => notMonotonic.tran(f64([0.25]), false), missing);
  assert.throws(() => notMonotonic.tranPoint([0.25], false), missing);
});

test("a LutMap transforms forward and inverse", () => {
  const lut = Mapping.lut([0, 0.5, 1.5, 3, 5], 1, 1);
  assert.deepEqual(plain(lut.tran(f64([1, 2.5, 5]))), [[0, 1, 5]]);
  assert.deepEqual(plain(lut.tran(f64([0, 1, 5]), false)), [[1, 2.5, 5]]);
});

test("an integral-field header takes two pixel axes to three world axes", () => {
  const ifu = expected("ifu");
  const frameSet = readHeader(ifu.fixture);
  assert.equal(frameSet.nin, 2);
  assert.equal(frameSet.nout, 3);
  const out = frameSet.tran(ifu.inputs);
  assertPoints(out, ifu.forward, ifu.ulps);
  ifu.formatted.forEach((texts, i) => {
    assert.equal(texts.length, 3);
    assert.deepEqual(frameSet.formatPoint(pointOf(ifu.forward, i)), texts);
  });
  // One point alone gives the bits it gives inside a bulk call.
  const centre = frameSet.tranPoint(pointOf(ifu.inputs, 1));
  assert.deepEqual(centre, pointOf(out, 1));
  assert.deepEqual(frameSet.formatPoint(centre), ifu.formatted[1]);
});

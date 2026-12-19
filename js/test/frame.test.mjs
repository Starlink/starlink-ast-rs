// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Every Frame and Mapping method that takes or returns a point, once each,
// and the 64-bit integer cards. The points are chosen so that each answer is
// exact: these tests check how points cross, not the library's arithmetic.

import { test } from "node:test";
import assert from "node:assert/strict";

import { FitsChan, Frame, FrameSet, Mapping } from "../dist/index.js";
import { headerCards } from "./helpers.mjs";

const plane = () => new Frame(2);
const right = Math.PI / 2;

test("format, unformat and formatPoint", () => {
  const frame = plane();
  assert.equal(frame.format(1, 1.5), "1.5");
  assert.equal(frame.format(2, NaN), "<bad>");
  assert.deepEqual(frame.unformat(1, "2.5 rest"), { value: 2.5, nchars: 4 });
  const nothing = frame.unformat(1, "junk");
  assert.ok(Number.isNaN(nothing.value));
  assert.equal(nothing.nchars, 0);
  assert.deepEqual(frame.formatPoint([1.5, NaN]), ["1.5", "<bad>"]);

  const sky = Frame.sky();
  assert.equal(sky.format(1, Math.PI), "12:00:00.0");
  assert.equal(sky.format(2, Math.PI / 4), "45:00:00");
  assert.deepEqual(sky.formatPoint([Math.PI, Math.PI / 4]), ["12:00:00.0", "45:00:00"]);
  assert.deepEqual(sky.unformat(1, "12:00:00"), { value: Math.PI, nchars: 8 });
  assert.deepEqual(sky.unformat(2, "45:00:00"), { value: Math.PI / 4, nchars: 8 });
});

test("norm", () => {
  assert.deepEqual(plane().norm([3, NaN]), [3, NaN]);
  assert.deepEqual(Frame.sky().norm([-1, 0]), [2 * Math.PI - 1, 0]);
});

test("distance, offset and offset2", () => {
  const frame = plane();
  assert.equal(frame.distance([0, 0], [3, 4]), 5);
  assert.ok(Number.isNaN(frame.distance([0, 0], [NaN, 4])));
  assert.equal(Frame.sky().distance([0, 0], [0, right]), right);
  assert.deepEqual(frame.offset([0, 0], [3, 4], 10), [6, 8]);
  assert.deepEqual(frame.offset2([1, 1], 0, 2), { point: [1, 3], angle: 0 });
});

test("angle and axAngle measure from axis 2 towards axis 1", () => {
  const frame = plane();
  assert.equal(frame.angle([1, 0], [0, 0], [0, 1]), -right);
  assert.equal(frame.angle([0, 1], [0, 0], [1, 0]), right);
  assert.equal(frame.axAngle([0, 0], [0, 1], 1), -right);
  assert.equal(frame.axAngle([0, 0], [0, 1], 2), 0);
  assert.equal(frame.axAngle([0, 0], [1, 0], 2), right);
});

test("axDistance and axOffset", () => {
  const frame = plane();
  assert.equal(frame.axDistance(1, 1.5, 4), 2.5);
  assert.equal(frame.axOffset(1, 1.5, 4), 5.5);
});

test("resolve and intersect", () => {
  const frame = plane();
  assert.deepEqual(frame.resolve([0, 0], [4, 0], [3, 2]), { point: [3, 0], d1: 3, d2: 2 });
  assert.deepEqual(frame.intersect([0, 0], [2, 2], [0, 2], [2, 0]), [1, 1]);
});

test("rate is the derivative of output ax1 with respect to input ax2", () => {
  assert.equal(Mapping.zoom(2, 2.5).rate([1, 1], 1, 1), 2.5);
  assert.equal(Mapping.zoom(2, 2.5).rate([1, 1], 2, 1), 0);
  const matrix = Mapping.matrix(2, 2, [1, 2, 3, 4]);
  assert.equal(matrix.rate([0, 0], 2, 1), 3);
  assert.equal(matrix.rate([0, 0], 1, 2), 2);
  assert.throws(() => matrix.rate([0, 0], 3, 1), RangeError);
  assert.throws(() => matrix.rate([0], 1, 1), RangeError);
});

test("convert gives a FrameSet, or null when there is no conversion", () => {
  const converted = Frame.sky().convert(Frame.sky("System=Galactic"));
  assert.ok(converted instanceof FrameSet);
  assert.equal(converted.frameAttr("current", "System"), "GALACTIC");
  assert.equal(Frame.spec().convert(Frame.sky()), null);
});

test("findFrame gives a FrameSet, or null when nothing matches", () => {
  const chan = new FitsChan();
  chan.putCards(headerCards("crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head"));
  const frameSet = chan.read();
  const sky = frameSet.findFrame(Frame.sky());
  assert.ok(sky instanceof FrameSet);
  assert.equal(sky.frameAttr("current", "System"), "FK5");
  const grid = frameSet.findFrame(new Frame(2), "GRID");
  assert.equal(grid.frameAttr("current", "Domain"), "GRID");
  assert.equal(frameSet.findFrame(new Frame(3)), null);
});

test("an axis of 0 or naxes + 1, or a point of the wrong length, is a RangeError", () => {
  const frame = plane();
  for (const axis of [0, 3, 1.5]) {
    assert.throws(() => frame.format(axis, 1), RangeError);
    assert.throws(() => frame.unformat(axis, "1"), RangeError);
    assert.throws(() => frame.axAngle([0, 0], [1, 1], axis), RangeError);
    assert.throws(() => frame.axDistance(axis, 1, 2), RangeError);
    assert.throws(() => frame.axOffset(axis, 1, 2), RangeError);
  }
  assert.throws(() => frame.distance([0], [1, 1]), RangeError);
  assert.throws(() => frame.formatPoint([1, 2, 3]), RangeError);
  assert.throws(() => frame.norm([1]), RangeError);
});

test("getFitsK and setFitsK carry 64-bit integers as bigint", () => {
  const big = 2n ** 53n + 1n;
  const chan = new FitsChan();
  chan.setFitsK("BIG", big, "above 2^53");
  chan.setFitsK("SMALL", -(2n ** 62n));
  chan.clear("Card");
  assert.equal(chan.getFitsK("BIG"), big);
  chan.clear("Card");
  assert.equal(chan.getFitsK("SMALL"), -(2n ** 62n));
  chan.clear("Card");
  assert.ok(chan.findFits("BIG", false).startsWith(`BIG     =     ${big} / above 2^53`), chan.cards()[0]);
  assert.throws(() => chan.setFitsK("OVER", 2n ** 63n), RangeError);
  assert.throws(() => chan.setFitsK("NUMBER", 5), TypeError);
  assert.equal(chan.getNumber("Ncard"), 2);
});

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Native text: a dump the C library wrote, the writer's options, and an
// object of a class this release does not read.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FrameSet, fromNative, toNative } from "../dist/index.js";
import { assertPoints, expected, pointOf, repoText } from "./helpers.mjs";

const lsst = expected("lsst");

test("a Native text the C library wrote reads and transforms as the library does", () => {
  const frameSet = fromNative(repoText(lsst.fixture));
  assert.ok(frameSet instanceof FrameSet);
  assertPoints(frameSet.tran(lsst.inputs), lsst.forward, lsst.ulps);
  lsst.formatted.forEach((texts, i) => {
    assert.deepEqual(frameSet.formatPoint(pointOf(lsst.forward, i)), texts);
  });
  assert.equal(toNative(frameSet), lsst.native);
});

test("toNative's options are the writer's Comment and Full", () => {
  const frameSet = fromNative(repoText(lsst.fixture));
  const plain = toNative(frameSet);
  assert.equal(toNative(frameSet, {}), plain);
  assert.equal(toNative(frameSet, { comment: true, full: 0 }), plain);

  const lines = (text) => text.split("\n");
  assert.ok(plain.includes("\t#"));
  assert.ok(!toNative(frameSet, { comment: false }).includes("\t#"));
  const defaults = (text) => lines(text).filter((line) => line.trimStart().startsWith("#")).length;
  assert.ok(defaults(plain) > 0);
  assert.equal(defaults(toNative(frameSet, { full: -1 })), 0);
  assert.ok(lines(toNative(frameSet, { full: 1 })).length > lines(plain).length);

  for (const options of [{ comment: false }, { full: -1 }, { full: 1 }]) {
    assert.equal(toNative(fromNative(toNative(frameSet, options))), plain, JSON.stringify(options));
  }
  assert.throws(() => toNative(frameSet, { comment: 1 }), TypeError);
  assert.throws(() => toNative(frameSet, { full: 0.5 }), RangeError);
});

test("an object of a class this release does not read throws a plain Error", () => {
  const text = repoText("crates/starlink-ast/tests/fixtures/xml/polygon.native");
  assert.throws(
    () => fromNative(text),
    (e) => e instanceof Error && !(e instanceof AstError) && e.message.includes("Polygon"),
  );
});

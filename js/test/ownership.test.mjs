// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Every object argument is copied: after each call the argument is still the
// caller's, unchanged, to use and free, and the result does not depend on it.

import { test } from "node:test";
import assert from "node:assert/strict";

import { FitsChan, FitsTable, Frame, FrameSet, Mapping, toNative } from "../dist/index.js";
import { headerCards } from "./helpers.mjs";

/** Uses `object` once, then frees it. */
function useAndFree(object) {
  assert.equal(typeof object.class, "string");
  object.free();
}

function pixels() {
  return new FrameSet(new Frame(2, "Domain=PIXELS"));
}

test("addFrame and remapFrame copy their Mapping and Frame", () => {
  const frameSet = pixels();
  const map = Mapping.zoom(2, 2);
  const frame = new Frame(2, "Domain=MM");
  frameSet.addFrame("base", map, frame);
  frame.set("Domain=CHANGED");
  map.set("Zoom=10");
  assert.deepEqual(map.tranPoint([1, 1]), [10, 10]);
  useAndFree(map);
  useAndFree(frame);
  assert.equal(frameSet.frameAttr("current", "Domain"), "MM");
  assert.deepEqual(frameSet.tranPoint([1, 1]), [2, 2]);

  const shift = Mapping.shift([1, 1]);
  frameSet.remapFrame("current", shift);
  assert.deepEqual(shift.tranPoint([0, 0]), [1, 1]);
  useAndFree(shift);
  assert.deepEqual(frameSet.tranPoint([1, 1]), [3, 3]);
});

test("Mapping.series and Mapping.parallel copy their Mappings", () => {
  const a = Mapping.zoom(1, 2);
  const b = Mapping.shift([1]);
  const series = Mapping.series(a, b);
  const parallel = Mapping.parallel(a, b);
  useAndFree(a);
  useAndFree(b);
  assert.deepEqual(series.tranPoint([3]), [7]);
  assert.deepEqual(parallel.tranPoint([3, 3]), [6, 4]);
});

test("Mapping.series(m, m) uses one Mapping twice", () => {
  const m = Mapping.zoom(1, 2);
  const twice = Mapping.series(m, m);
  assert.deepEqual(twice.tranPoint([3]), [12]);
  assert.deepEqual(m.tranPoint([3]), [6]);
  useAndFree(m);
  assert.deepEqual(twice.tranPoint([3]), [12]);
});

test("a FrameSet passed as a Mapping or a Frame is copied", () => {
  const frameSet = pixels();
  frameSet.addFrame("base", Mapping.zoom(2, 2), new Frame(2, "Domain=MM"));
  const series = Mapping.series(frameSet, Mapping.shift([1, 1]));
  const compound = Frame.compound(frameSet, new Frame(1));
  assert.equal(frameSet.current, 2);
  useAndFree(frameSet);
  assert.deepEqual(series.tranPoint([1, 1]), [3, 3]);
  assert.equal(compound.naxes, 3);
});

test("Frame.compound and new FrameSet copy their Frames", () => {
  const sky = Frame.sky();
  const spec = Frame.spec();
  const compound = Frame.compound(sky, spec);
  useAndFree(sky);
  useAndFree(spec);
  assert.equal(compound.class, "CmpFrame");
  assert.equal(compound.naxes, 3);

  const base = new Frame(2, "Domain=BASE");
  const frameSet = new FrameSet(base, "Title=Mine");
  base.set("Domain=CHANGED");
  useAndFree(base);
  assert.equal(frameSet.frameAttr("base", "Domain"), "BASE");
  assert.equal(frameSet.get("Title"), "Mine");
});

test("putTable and putTables copy their tables", () => {
  const table = new FitsTable();
  table.addColumn("X", "double");
  table.putColumnData("X", new Float64Array([1, 2]));
  const chan = new FitsChan();
  chan.putTable(table, "ONE");
  chan.putTables({ TWO: table });
  table.putColumnData("X", new Float64Array([5, 6, 7]));
  assert.equal(table.nrow, 3);
  useAndFree(table);
  const tables = chan.getTables();
  assert.deepEqual(Object.keys(tables).sort(), ["ONE", "TWO"]);
  for (const held of Object.values(tables)) {
    assert.deepEqual(Array.from(held.getColumnData("X")), [1, 2]);
  }
});

test("write, toNative, convert and findFrame leave their argument the caller's", () => {
  const chan = new FitsChan();
  chan.putCards(headerCards("crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head"));
  const frameSet = chan.read();
  const before = toNative(frameSet);

  const out = new FitsChan("Encoding=FITS-WCS");
  assert.equal(out.write(frameSet), 1);
  assert.ok(toNative(frameSet).length > 0);
  assert.equal(toNative(frameSet), before);

  const converted = Frame.sky().convert(frameSet);
  assert.equal(frameSet.base, 1);
  assert.equal(frameSet.current, 2);
  const found = Frame.sky().findFrame(frameSet);
  assert.equal(toNative(frameSet), before);
  useAndFree(frameSet);
  assert.ok(converted instanceof FrameSet);
  assert.ok(found instanceof FrameSet);
  assert.ok(out.cards().length > 0);

  const template = Frame.sky();
  const target = pixels();
  target.addFrame("base", Mapping.unit(2), Frame.sky("System=Galactic"));
  const match = target.findFrame(template);
  useAndFree(template);
  assert.equal(match.frameAttr("current", "System"), "GALACTIC");
});

test("copy() is independent of its source", () => {
  const zoom = Mapping.zoom(2, 2);
  const copy = zoom.copy();
  zoom.set("Zoom=3");
  assert.equal(copy.getNumber("Zoom"), 2);
  useAndFree(copy);
  assert.deepEqual(zoom.tranPoint([1, 1]), [3, 3]);

  const frame = new Frame(2, "Title=One");
  const frameCopy = frame.copy();
  frameCopy.set("Title=Two");
  assert.equal(frame.get("Title"), "One");

  const frameSet = pixels();
  const frameSetCopy = frameSet.copy();
  frameSetCopy.addFrame("base", Mapping.unit(2), new Frame(2));
  assert.equal(frameSet.nframe, 1);
  assert.equal(frameSetCopy.nframe, 2);
});

test("an argument of the wrong class is a TypeError naming the parameter", () => {
  const frame = new Frame(2);
  const map = Mapping.zoom(2, 2);
  const frameSet = pixels();
  const chan = new FitsChan();
  const table = new FitsTable();
  const wrong = (call, param, wanted) =>
    assert.throws(call, (e) => e instanceof TypeError && e.message === `${param} must be ${wanted}`);
  const frameLike = "a Frame, FrameSet, Plot or Plot3D";
  const mappingLike = "a Mapping, FrameSet, Plot or Plot3D";
  const object = "a Frame, Mapping, FrameSet, Plot or Plot3D";

  wrong(() => new FrameSet(map), "frame", frameLike);
  wrong(() => Frame.compound(frame, map), "b", frameLike);
  wrong(() => Frame.flux(1, map), "specFrame", frameLike);
  wrong(() => Frame.specFlux(null, frame), "spec", frameLike);
  wrong(() => Mapping.series(frame, map), "a", mappingLike);
  wrong(() => Mapping.parallel(map, table), "b", mappingLike);
  wrong(() => Mapping.series(null, map), "a", mappingLike);
  wrong(() => frameSet.addFrame("base", frame, frame), "map", mappingLike);
  wrong(() => frameSet.addFrame("base", map, map), "frame", frameLike);
  wrong(() => frameSet.remapFrame("base", frame), "map", mappingLike);
  wrong(() => frameSet.convert(map), "to", frameLike);
  wrong(() => frameSet.findFrame(chan), "template", frameLike);
  wrong(() => toNative(chan), "obj", object);
  wrong(() => chan.write(table), "obj", object);
  wrong(() => chan.putTable(frame, "T"), "table", "a FitsTable");
  wrong(() => chan.putTables({ T: new FitsChan() }), 'tables["T"]', "a FitsTable");
  wrong(() => new FitsTable(table), "header", "a FitsChan");

  assert.equal(frameSet.nframe, 1);
  assert.deepEqual(Object.keys(chan.getTables()), []);
});

test("invert() changes the object; simplify() gives a new one", () => {
  const zoom = Mapping.zoom(2, 2);
  zoom.invert();
  assert.equal(zoom.getBoolean("Invert"), true);
  assert.deepEqual(zoom.tranPoint([4, 4]), [2, 2]);
  const simple = zoom.simplify();
  assert.equal(zoom.getBoolean("Invert"), true);
  assert.equal(zoom.getNumber("Zoom"), 2);
  assert.deepEqual(simple.tranPoint([4, 4]), [2, 2]);
  simple.invert();
  assert.deepEqual(zoom.tranPoint([4, 4]), [2, 2]);
});

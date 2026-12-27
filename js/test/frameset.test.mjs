// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The FrameSet helpers: Frames by Ident and by reference, their attributes and
// classes, and the axes of a cube taken apart.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FitsChan, Frame, FrameSet, Mapping, toNative } from "../dist/index.js";
import { headerCards } from "./helpers.mjs";

const inputs = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/";

function readHeader(name) {
  const chan = new FitsChan();
  chan.putCards(headerCards(inputs + name));
  return chan.read();
}

/** GRID, the primary celestial description (current), and alternate A. */
const alternates = () => readHeader("skyref-alt.head");

test("invert() swaps a FrameSet's base and current Frames, and so its directions", () => {
  // Two pixel axes and three world axes, the third a constant.
  const build = () => {
    const frameSet = new FrameSet(new Frame(2, "Domain=PIXELS"));
    const map = Mapping.series(Mapping.perm([1, 2], [1, 2, -1], [7.5]), Mapping.zoom(3, 2));
    frameSet.addFrame("base", map, new Frame(3, "Domain=WORLD"));
    return frameSet;
  };
  const frameSet = build();
  const unchanged = build();
  const [base, current] = [frameSet.base, frameSet.current];

  frameSet.invert();
  assert.deepEqual([frameSet.base, frameSet.current], [current, base]);
  assert.deepEqual([frameSet.nin, frameSet.nout, frameSet.naxes], [3, 2, 2]);
  assert.equal(frameSet.get("Domain"), "PIXELS");
  assert.deepEqual(frameSet.tranPoint([20, 40, 15]), [10, 20]);
  assert.deepEqual(frameSet.tranPoint([10, 20], false), [20, 40, 15]);
  assert.deepEqual(frameSet.tranPoint([20, 40, 15]), unchanged.tranPoint([20, 40, 15], false));

  frameSet.invert();
  assert.deepEqual([frameSet.base, frameSet.current], [base, current]);
  assert.deepEqual(frameSet.tranPoint([10, 20]), [20, 40, 15]);
});

test("findIdent finds the Frame of an alternate description", () => {
  const frameSet = alternates();
  assert.equal(frameSet.findIdent("A"), 3);
  assert.equal(frameSet.frameAttr(3, "Ident"), "A");
  assert.equal(frameSet.findIdent("Z"), null);
});

test("frameAttr reads every Frame and leaves current as it was", () => {
  const frameSet = alternates();
  assert.equal(frameSet.current, 2);
  const systems = [];
  for (let i = 1; i <= frameSet.nframe; i++) {
    systems.push(frameSet.frameAttr(i, "System"));
  }
  assert.deepEqual(systems, ["Cartesian", "FK5", "GALACTIC"]);
  assert.equal(frameSet.frameAttr("base", "Domain"), "GRID");
  assert.equal(frameSet.frameAttr("current", "System"), "FK5");
  assert.equal(frameSet.current, 2);
});

test("class and isA describe the FrameSet; frameAttr and frameIsA its Frames", () => {
  const frameSet = alternates();
  assert.equal(frameSet.class, "FrameSet");
  assert.equal(frameSet.frameAttr("current", "Class"), "SkyFrame");
  assert.ok(frameSet.isA("FrameSet") && frameSet.isA("Frame") && frameSet.isA("Mapping"));
  assert.equal(frameSet.isA("SkyFrame"), false);
  assert.equal(frameSet.frameIsA("current", "SkyFrame"), true);
  assert.equal(frameSet.frameIsA("base", "SkyFrame"), false);
  assert.equal(frameSet.frameIsA(1, "Frame"), true);
});

test("setFrameAttr is the three calls it replaces", () => {
  const settings = "Title=Galactic view, Digits=9";
  const one = alternates();
  one.setFrameAttr(3, settings);
  const three = alternates();
  const current = three.current;
  three.current = 3;
  three.set(settings);
  three.current = current;
  assert.equal(toNative(one), toNative(three));
  assert.equal(one.current, current);
  assert.equal(one.frameAttr(3, "Title"), "Galactic view");
});

test("setFrameAttr restores current when a setting throws", () => {
  const frameSet = alternates();
  assert.throws(
    () => frameSet.setFrameAttr(3, "Nonsense=1"),
    (e) => e instanceof AstError && e.code === "AST__BADAT",
  );
  assert.equal(frameSet.current, 2);
});

test("pickAxes and mapSplit take a cube's celestial and spectral axes apart", () => {
  // Wavelength on pixel axis 1, the sky on pixel axes 2 and 3.
  const cube = readHeader("cube-reorder.head");
  const pixel = [10, 20, 30];
  const world = cube.tranPoint(pixel);

  const picked = cube.pickAxes([2, 3]);
  assert.equal(picked.frame.class, "SkyFrame");
  assert.equal(picked.map.nin, 3);
  assert.equal(picked.map.nout, 2);
  assert.deepEqual(picked.map.tranPoint(world), [world[1], world[2]]);

  const spectral = cube.mapSplit([1]);
  assert.deepEqual(spectral.outAxes, [1]);
  assert.equal(spectral.map.nin, 1);
  assert.equal(spectral.map.nout, 1);
  assert.deepEqual(spectral.map.tranPoint([pixel[0]]), [world[0]]);

  const sky = cube.mapSplit([2, 3]);
  assert.deepEqual(sky.outAxes, [2, 3]);
  assert.deepEqual(sky.map.tranPoint([pixel[1], pixel[2]]), [world[1], world[2]]);

  assert.equal(cube.mapSplit([2]), null);
});

test("a Frame reference is a whole number from 1 to nframe, 'base' or 'current'", () => {
  const frameSet = alternates();
  assert.equal(frameSet.frame("base").get("Domain"), "GRID");
  assert.equal(frameSet.frame(frameSet.nframe).get("Ident"), "A");
  for (const bad of [0, 1.5, frameSet.nframe + 1, "Base", "", NaN]) {
    assert.throws(() => frameSet.frame(bad), RangeError, String(bad));
    assert.throws(() => frameSet.frameAttr(bad, "Class"), RangeError, String(bad));
    assert.throws(() => {
      frameSet.current = bad;
    }, RangeError);
  }
  assert.equal(frameSet.current, 2);
});

test("base and current take a reference and read as a number", () => {
  const frameSet = alternates();
  frameSet.current = "base";
  assert.equal(frameSet.current, 1);
  frameSet.current = 3;
  frameSet.base = "current";
  assert.equal(frameSet.base, 3);
});

test("addFrame, remapFrame, mapping and removeFrame", () => {
  const frameSet = new FrameSet(new Frame(2, "Domain=PIXELS"));
  frameSet.addFrame("base", Mapping.zoom(2, 2), new Frame(2, "Domain=MM"));
  assert.equal(frameSet.nframe, 2);
  assert.equal(frameSet.current, 2);
  assert.deepEqual(frameSet.tranPoint([1, 2]), [2, 4]);
  frameSet.remapFrame("current", Mapping.shift([1, 1]));
  assert.deepEqual(frameSet.tranPoint([1, 2]), [3, 5]);
  assert.deepEqual(frameSet.mapping("current", "base").tranPoint([3, 5]), [1, 2]);
  frameSet.removeFrame(1);
  assert.equal(frameSet.nframe, 1);
  assert.equal(frameSet.frameAttr("current", "Domain"), "MM");
});

test("a simplified FrameSet is a FrameSet that transforms alike", () => {
  const cube = readHeader("cube-reorder.head");
  const simple = cube.simplify();
  assert.ok(simple instanceof FrameSet);
  assert.equal(simple.nframe, cube.nframe);
  assert.deepEqual(simple.tranPoint([10, 20, 30]), cube.tranPoint([10, 20, 30]));
});

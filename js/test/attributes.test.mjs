// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Attributes by name, and class membership.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FitsChan, Frame, Mapping } from "../dist/index.js";
import { headerCards } from "./helpers.mjs";

const inputs = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/";

function readHeader(name) {
  const chan = new FitsChan();
  chan.putCards(headerCards(inputs + name));
  return chan.read();
}

test("has tells a name the object has from one it lacks or misspells", () => {
  const frame = new Frame(2);
  assert.equal(frame.has("Title"), true);
  assert.equal(frame.has("Equinox"), false);
  assert.equal(frame.has("Titel"), false);
  assert.equal(Frame.sky().has("Equinox"), true);
});

test("IsLatAxis(i) and IsLonAxis(i) reach the SkyFrame that holds axis i", () => {
  // Wavelength, right ascension, declination.
  const cube = readHeader("cube-reorder.head");
  assert.equal(cube.frameAttr("current", "Class"), "CmpFrame");
  const expected = [null, [false, true], [true, false]];
  for (let i = 1; i <= 3; i++) {
    const names = [`IsLatAxis(${i})`, `IsLonAxis(${i})`];
    if (expected[i - 1] === null) {
      for (const name of names) {
        assert.equal(cube.has(name), false, name);
        assert.throws(
          () => cube.get(name),
          (e) => e instanceof AstError && e.code === "AST__BADAT",
          name,
        );
      }
    } else {
      assert.ok(names.every((name) => cube.has(name)));
      assert.deepEqual(
        names.map((name) => cube.getBoolean(name)),
        expected[i - 1],
      );
    }
  }
});

test("a ZoomMap's Zoom and a LutMap's LutInterp set and read by name", () => {
  const zoom = Mapping.zoom(2, 2.5);
  assert.equal(zoom.getNumber("Zoom"), 2.5);
  zoom.set("Zoom=4");
  assert.equal(zoom.getNumber("Zoom"), 4);
  assert.deepEqual(zoom.tranPoint([1, 2]), [4, 8]);

  const lut = Mapping.lut([0, 10], 1, 1);
  assert.equal(lut.getNumber("LutInterp"), 0);
  assert.deepEqual(lut.tranPoint([1.25]), [2.5]);
  lut.setAttr("LutInterp", 1);
  assert.equal(lut.getNumber("LutInterp"), 1);
  assert.deepEqual(lut.tranPoint([1.25]), [0]);
});

test("setAttr takes a string, a number or a boolean", () => {
  const frame = new Frame(2);
  frame.setAttr("Title", "Pixels, binned");
  assert.equal(frame.get("Title"), "Pixels, binned");
  frame.setAttr("Digits", 9);
  assert.equal(frame.getNumber("Digits"), 9);
  frame.setAttr("Permute", true);
  assert.equal(frame.getBoolean("Permute"), true);
  frame.setAttr("Permute", false);
  assert.equal(frame.getBoolean("Permute"), false);
  assert.throws(() => frame.setAttr("Digits", {}), TypeError);
});

test("getNumber and getBoolean read get's text as a number and a boolean", () => {
  const frame = new Frame(3);
  assert.equal(frame.get("Naxes"), "3");
  assert.equal(frame.getNumber("Naxes"), 3);
  const unit = Mapping.unit(2);
  assert.equal(unit.get("Invert"), "0");
  assert.equal(unit.getBoolean("Invert"), false);
  unit.invert();
  assert.equal(unit.getBoolean("Invert"), true);
});

test("getNumber is NaN for text that is not a number, blank text included", () => {
  const frame = new Frame(2);
  frame.setAttr("Label(1)", "Right ascension");
  assert.ok(Number.isNaN(frame.getNumber("Label(1)")));
  // An empty value is stored as one space, as in C.
  frame.setAttr("Label(1)", "");
  assert.equal(frame.get("Label(1)"), " ");
  assert.ok(Number.isNaN(frame.getNumber("Label(1)")));
});

test("test and clear see and remove a value that was set", () => {
  const frame = new Frame(2);
  assert.equal(frame.test("Title"), false);
  frame.set("Title=Mine");
  assert.equal(frame.test("Title"), true);
  frame.clear("Title");
  assert.equal(frame.test("Title"), false);
  assert.equal(frame.get("Title"), "2-d coordinate system");
});

test("isA goes up the hierarchy, not across it, and throws for a name that is no class", () => {
  const frameSet = readHeader("class-spec.head");
  const spectral = frameSet.frame("current");
  assert.equal(spectral.class, "DSBSpecFrame");
  for (const name of ["DSBSpecFrame", "SpecFrame", "Frame"]) {
    assert.equal(spectral.isA(name), true, name);
  }
  for (const name of ["SkyFrame", "Mapping", "FrameSet"]) {
    assert.equal(spectral.isA(name), false, name);
  }
  assert.ok(frameSet.isA("Frame") && frameSet.isA("Mapping"));
  const zoom = Mapping.zoom(1, 2);
  assert.ok(zoom.isA("ZoomMap") && zoom.isA("Mapping"));
  assert.equal(zoom.isA("Frame"), false);
  for (const object of [spectral, frameSet, zoom]) {
    assert.throws(() => object.isA("NoSuchClass"), RangeError);
  }
});

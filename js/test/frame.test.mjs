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

test("flux converts between flux systems at the spectral value", () => {
  const spectrum = Frame.spec("System=FREQ,Unit=Hz");
  const from = Frame.flux(5.99584916e14, spectrum, "System=FLXDNW,Unit=erg/s/cm**2/Angstrom");
  const to = Frame.flux(5.99584916e14, spectrum, "System=FLXDN,Unit=Jy");
  assert.equal(from.class, "FluxFrame");
  assert.equal(from.naxes, 1);
  assert.equal(from.getNumber("SpecVal"), 5.99584916e14);
  assert.equal(from.test("SpecVal"), false);
  const conversion = from.convert(to);
  assert.equal(conversion.get("Unit"), "Jy");
  // 1e-17 erg/s/cm^2/Angstrom at 5000 Angstrom, from F_nu = F_lambda lambda^2 / c.
  const jansky = conversion.tranPoint([1e-17])[0];
  assert.ok(Math.abs(jansky / 8.339102379953801e-6 - 1) < 1e-8, String(jansky));

  // The spectral value is what relates the two systems.
  assert.equal(Frame.flux(null, null, "System=FLXDNW").convert(Frame.flux()), null);
});

test("flux needs no spectral value to change units within a system", () => {
  for (const none of [undefined, null, NaN]) {
    const jansky = Frame.flux(none, none === undefined ? undefined : null, "Unit=Jy");
    assert.equal(jansky.get("SpecVal"), "<bad>");
    const [milli] = jansky.convert(Frame.flux(none, null, "Unit=mJy")).tranPoint([1.5]);
    assert.ok(Math.abs(milli - 1500) < 1e-9, String(milli));
  }
  assert.equal(Frame.flux().get("System"), "FLXDN");
});

test("flux copies its SpecFrame", () => {
  const spectrum = Frame.spec("System=FREQ,Unit=Hz");
  const flux = Frame.flux(6e14, spectrum);
  spectrum.set("System=WAVE");
  spectrum.free();
  assert.match(flux.get("Title"), /Hz$/);
});

test("dsbSpec makes a DSBSpecFrame", () => {
  const dsb = Frame.dsbSpec("System=FREQ,Unit=GHz,DSBCentre=350,IF=4,SideBand=USB");
  assert.equal(dsb.class, "DSBSpecFrame");
  assert.equal(dsb.isA("SpecFrame"), true);
  assert.equal(dsb.get("SideBand"), "USB");
  assert.equal(dsb.getNumber("IF"), 4);
  assert.equal(Frame.dsbSpec().test("System"), false);
});

test("specFlux joins a SpecFrame and a FluxFrame", () => {
  const spec = Frame.spec("System=WAVE,Unit=Angstrom");
  const both = Frame.specFlux(
    spec,
    Frame.flux(null, null, "System=FLXDNW,Unit=erg/s/cm**2/Angstrom"),
    "Title=Spectrum",
  );
  assert.equal(both.class, "SpecFluxFrame");
  assert.equal(both.naxes, 2);
  assert.equal(both.get("Title"), "Spectrum");
  assert.equal(both.get("Unit(2)"), "erg/s/cm**2/Angstrom");
  // Each point's own wavelength is where its flux is converted.
  const jansky = Frame.specFlux(spec, Frame.flux(null, null, "Unit=Jy"));
  const conversion = both.convert(jansky);
  const [wavelength, flux] = conversion.tranPoint([5000, 1e-17]);
  assert.ok(Math.abs(wavelength / 5000 - 1) < 1e-12);
  assert.ok(Math.abs(flux / 8.339102379953801e-6 - 1) < 1e-8, String(flux));
  const twice = conversion.tranPoint([10000, 1e-17])[1];
  assert.ok(Math.abs(twice / flux - 4) < 1e-12, String(twice / flux));
});

test("flux and specFlux take a DSBSpecFrame, whose sidebands count when it aligns them", () => {
  // The local oscillator is at 341.8 GHz, so 338.6 is the image of 345 GHz.
  const sideband = (name, align) =>
    Frame.dsbSpec(
      "StdOfRest=Topo,System=FREQ,Unit=GHz,DSBCentre=345.8,IF=-4," +
        `SideBand=${name},AlignSideBand=${align}`,
    );
  const flux = (value, spec) => Frame.flux(value, spec, "System=FLXDNW");
  const jansky = (align) => Frame.flux(345, sideband("USB", align), "Unit=Jy");
  assert.ok(jansky(0).convert(flux(345, sideband("LSB", 0))) instanceof FrameSet);
  assert.equal(jansky(1).convert(flux(345, sideband("LSB", 1))), null);
  assert.ok(jansky(1).convert(flux(338.6, sideband("LSB", 1))) instanceof FrameSet);

  const both = Frame.specFlux(sideband("USB", 0), Frame.flux());
  assert.equal(both.get("Label(1)"), "Frequency (USB)");
  both.set("SideBand(1)=LSB");
  assert.equal(both.get("Title"), "Flux density versus Frequency (LSB)");
});

test("a Frame of the wrong class given to flux or specFlux is a TypeError", () => {
  const wrong = (call, message) =>
    assert.throws(call, (e) => e instanceof TypeError && e.message === message);
  const spec = Frame.spec();
  const flux = Frame.flux();
  const frameSet = new FrameSet(spec);
  wrong(() => Frame.flux(1, Frame.sky()), "specFrame must be a SpecFrame, not a SkyFrame");
  wrong(() => Frame.flux(1, frameSet), "specFrame must be a SpecFrame, not a FrameSet");
  wrong(() => Frame.specFlux(flux, flux), "spec must be a SpecFrame, not a FluxFrame");
  wrong(() => Frame.specFlux(spec, spec), "flux must be a FluxFrame, not a SpecFrame");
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

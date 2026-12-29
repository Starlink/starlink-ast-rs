// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Reading FITS headers: transforms, the round trip through Native text,
// errors, warnings, and the cards themselves.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FitsChan, FrameSet, fromNative, toNative } from "../dist/index.js";
import { assertPoints, expected, headerCards, pointOf } from "./helpers.mjs";

const tan = expected("tan-cdmatrix");
const zeropv = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-zeropv.head";

function fitsChan(cards, options) {
  const chan = new FitsChan(options);
  chan.putCards(cards);
  return chan;
}

test("a FITS header reads and transforms as the library does", () => {
  const frameSet = fitsChan(headerCards(tan.fixture)).read();
  assert.ok(frameSet instanceof FrameSet);
  assertPoints(frameSet.tran(tan.inputs), tan.forward, tan.ulps);
  tan.formatted.forEach((texts, i) => {
    assert.deepEqual(frameSet.formatPoint(pointOf(tan.forward, i)), texts);
  });
  assert.equal(toNative(frameSet), tan.native);
});

test("FITS to Native to FITS gives the cards the library writes", () => {
  const frameSet = fitsChan(headerCards(tan.fixture)).read();
  const back = fromNative(toNative(frameSet));
  const out = new FitsChan("Encoding=FITS-WCS");
  assert.equal(out.write(back), 1);
  assert.deepEqual(out.cards(), tan.fits);
});

test("a second read finds nothing", () => {
  const chan = fitsChan(headerCards(tan.fixture));
  assert.ok(chan.read() instanceof FrameSet);
  assert.equal(chan.read(), null);
});

test("an unreadable header throws the library's error", () => {
  const chan = fitsChan([
    "NAXIS1  =                  100",
    "NAXIS2  =                  100",
    "CTYPE1  = 'RA---XXX'",
    "CTYPE2  = 'DEC--XXX'",
    "CRVAL1  =              180.000",
    "CRVAL2  =               45.000",
    "CRPIX1  =               50.000",
    "CRPIX2  =               50.000",
    "CDELT1  =              -0.0100",
    "CDELT2  =               0.0100",
  ]);
  assert.throws(
    () => chan.read(),
    (e) => e instanceof AstError && e.code === "AST__BDFTS" && e.messages.length >= 1,
  );
});

test("warnings() lists those of the most recent read", () => {
  const chan = fitsChan(headerCards(zeropv));
  chan.read();
  const warnings = chan.warnings();
  assert.ok(warnings.some((w) => w.includes("PV2_1")), JSON.stringify(warnings));
  chan.putCards(headerCards(tan.fixture));
  chan.read();
  assert.deepEqual(chan.warnings(), []);
});

test("the integers of the constructor's options decide how a header is read", () => {
  // PV1_4 is a distortion coefficient under the distorted TAN convention and
  // the LATPOLE of the published standard, which PolyTan decides between.
  const tpv = [...headerCards(tan.fixture), "PV1_4   =                  0.5"];
  const readTan = (options) => toNative(fitsChan(tpv, options).read());
  const standard = readTan("PolyTan=0");
  const distorted = readTan("PolyTan=1");
  assert.notEqual(standard, distorted);
  assert.equal(readTan(undefined), standard);
  assert.equal(readTan("SipReplace=1,PolyTan=5"), distorted);

  // Only an inverse found by iteration sets IterInverse.
  const sip = headerCards("crates/starlink-ast/tests/fixtures/wcsconv/inputs/sip.head");
  const iterates = (options) => /IterInv = 1/.test(toNative(fitsChan(sip, options).read()));
  assert.equal(iterates(undefined), false);
  assert.equal(iterates("SipReplace=1,PolyTan=5"), false);
  assert.equal(iterates("SipReplace=0"), false);
  assert.equal(iterates("SipReplace=-1"), true);

  const chan = new FitsChan("SipReplace=-3,PolyTan=5");
  assert.equal(chan.getNumber("SipReplace"), -1);
  assert.equal(chan.getNumber("PolyTan"), 5);
});

test("cards() lists every card and leaves the current card where it was", () => {
  const chan = fitsChan(headerCards(tan.fixture));
  chan.set("Card=3");
  const cards = chan.cards();
  assert.equal(cards.length, chan.getNumber("Ncard"));
  assert.equal(chan.getNumber("Card"), 3);
  assert.ok(cards[0].startsWith("NAXIS1  ="), cards[0]);
  assert.ok(cards.every((card) => card.length === 80));
});

test("putCards takes one string of 80-character cards or an array of cards", () => {
  const lines = headerCards(tan.fixture);
  const fromArray = fitsChan(lines);
  const fromString = fitsChan(lines.map((line) => line.padEnd(80)).join(""));
  assert.deepEqual(fromString.cards(), fromArray.cards());
  assert.equal(toNative(fromString.read()), toNative(fromArray.read()));
  assert.throws(() => new FitsChan().putCards([1, 2]), TypeError);
  assert.throws(() => new FitsChan().putCards(7), TypeError);
});

test("putCards replaces the cards held", () => {
  const chan = fitsChan(headerCards(zeropv));
  chan.putCards(headerCards(tan.fixture));
  assert.deepEqual(chan.cards(), fitsChan(headerCards(tan.fixture)).cards());
});

test("the card getters read values, and null for a card that is missing", () => {
  const chan = fitsChan(headerCards(tan.fixture));
  const fresh = (get) => {
    chan.clear("Card");
    return get();
  };
  assert.equal(fresh(() => chan.getFitsS("CTYPE1")), "RA---TAN");
  assert.equal(fresh(() => chan.getFitsF("CRVAL2")), 45);
  assert.equal(fresh(() => chan.getFitsI("NAXIS1")), 100);
  assert.equal(fresh(() => chan.testFits("CRVAL1")), true);
  assert.equal(fresh(() => chan.testFits("NOSUCH")), false);
  assert.equal(
    fresh(() => chan.findFits("CRPIX2", false)),
    "CRPIX2  =                 50.0 / Reference pixel axis 2".padEnd(80),
  );
  for (const get of [
    () => chan.getFitsS("NOSUCH"),
    () => chan.getFitsF("NOSUCH"),
    () => chan.getFitsI("NOSUCH"),
    () => chan.getFitsL("NOSUCH"),
    () => chan.getFitsCF("NOSUCH"),
    () => chan.getFitsCN("NOSUCH"),
    () => chan.getFitsK("NOSUCH"),
    () => chan.findFits("NOSUCH", false),
  ]) {
    assert.equal(fresh(get), null);
  }
});

test("the card setters write each type of value", () => {
  const chan = new FitsChan();
  chan.setFitsS("S", "text", "a string");
  chan.setFitsF("F", 2.5);
  chan.setFitsI("I", -7);
  chan.setFitsL("L", true);
  chan.setFitsCF("CF", [1.5, -2]);
  chan.setFitsCN("CN", "continued");
  chan.setFitsU("U", "no value");
  chan.setFitsCM("a comment");
  const fresh = (get) => {
    chan.clear("Card");
    return get();
  };
  assert.equal(fresh(() => chan.getFitsS("S")), "text");
  assert.equal(fresh(() => chan.getFitsF("F")), 2.5);
  assert.equal(fresh(() => chan.getFitsI("I")), -7);
  assert.equal(fresh(() => chan.getFitsL("L")), true);
  assert.deepEqual(fresh(() => chan.getFitsCF("CF")), [1.5, -2]);
  assert.equal(fresh(() => chan.getFitsCN("CN")), "continued");
  assert.equal(fresh(() => chan.testFits("U")), false);
  assert.equal(chan.getNumber("Ncard"), 8);
  assert.throws(() => chan.setFitsI("I", 1.5), RangeError);
  assert.throws(() => chan.setFitsCF("CF", [1]), RangeError);
  chan.clear("Card");
  chan.delFits();
  assert.equal(chan.getNumber("Ncard"), 7);
});

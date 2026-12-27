// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// FITS binary tables: a -TAB header's table built from typed arrays and
// supplied up front or on demand, the table source's failures, and every
// column type.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FitsChan, FitsTable, Frame, FrameSet, Mapping, toNative } from "../dist/index.js";
import "./helpers.mjs";

const wavelengths = [0, 0.5, 1.5, 3, 5];

/** The cards of a spectral axis that the library writes as WAVE-TAB. */
function tabCards() {
  const frameSet = new FrameSet(new Frame(1, "Domain=PIXELS"));
  frameSet.addFrame("base", Mapping.lut(wavelengths, 1, 1), Frame.spec("System=WAVE, Unit=nm"));
  const chan = new FitsChan("Encoding=FITS-WCS, CDMatrix=1, TabOK=1");
  assert.equal(chan.write(frameSet), 1);
  assert.deepEqual(Object.keys(chan.getTables()), ["WCS-TAB"]);
  const cards = chan.cards();
  assert.ok(cards.some((card) => card.includes("'WAVE-TAB'")));
  return cards;
}

/** The WCS-TAB table, built here: one coordinate at five points. */
function coordinates() {
  const table = new FitsTable();
  table.addColumn("COORDS1", "double", [1, 5], "nm");
  table.putColumnData("COORDS1", new Float64Array(wavelengths));
  return table;
}

function chanOf(cards) {
  const chan = new FitsChan("TabOK=1");
  chan.putCards(cards);
  return chan;
}

test("a -TAB table supplied up front or through the callback reads alike", () => {
  const cards = tabCards();
  const single = chanOf(cards);
  single.putTable(coordinates(), "WCS-TAB");
  const several = chanOf(cards);
  several.putTables({ "WCS-TAB": coordinates() });
  const onDemand = chanOf(cards);
  const asked = [];
  onDemand.setTableSource((extname, extver, extlevel) => {
    asked.push([extname, extver, extlevel]);
    return coordinates();
  });

  const read = [single, several, onDemand].map((chan) => chan.read());
  assert.deepEqual(asked, [["WCS-TAB", 1, 1]]);
  assert.equal(toNative(read[1]), toNative(read[0]));
  assert.equal(toNative(read[2]), toNative(read[0]));
  assert.deepEqual(Array.from(read[0].tran([new Float64Array([1, 2.5, 5])])[0]), [0, 1, 5]);
});

test("a table source that throws makes read() throw that same value", () => {
  const chan = chanOf(tabCards());
  const failure = new Error("no table here");
  chan.setTableSource(() => {
    throw failure;
  });
  assert.throws(
    () => chan.read(),
    (e) => e === failure,
  );
  chan.setTableSource(() => coordinates());
  assert.ok(chan.read() instanceof FrameSet);
});

test("a table source that uses the FitsChan being read makes read() throw what that raised", () => {
  const chan = chanOf(tabCards());
  let raised;
  chan.setTableSource(() => {
    try {
      chan.cards();
    } catch (e) {
      raised = e;
      throw e;
    }
    return coordinates();
  });
  assert.throws(
    () => chan.read(),
    (e) => e === raised && e instanceof Error,
  );
  chan.setTableSource(() => coordinates());
  assert.ok(chan.read() instanceof FrameSet);
});

test("a table source that returns a Promise, or no table, is a TypeError", () => {
  const chan = chanOf(tabCards());
  chan.setTableSource(async () => coordinates());
  assert.throws(() => chan.read(), TypeError);
  chan.setTableSource(() => 42);
  assert.throws(() => chan.read(), TypeError);
  chan.setTableSource(() => {
    const table = coordinates();
    table.free();
    return table;
  });
  assert.throws(
    () => chan.read(),
    (e) => e instanceof TypeError && e.message === "the table source's result has been freed",
  );
  chan.setTableSource(() => null);
  assert.throws(
    () => chan.read(),
    (e) => e instanceof AstError && e.code === "AST__NOTAB",
  );
  chan.setTableSource(() => coordinates());
  assert.ok(chan.read() instanceof FrameSet);
});

test("a string holding a NUL, which ends a FITS string, is a RangeError", () => {
  const table = new FitsTable();
  table.addColumn("NAME", "string");
  assert.throws(
    () => table.putColumnData("NAME", ["one", "t\0wo"]),
    (e) => e instanceof RangeError && /element 2 of data/.test(e.message),
  );
  assert.equal(table.nrow, 0);
});

test("every column type returns the data put in it, through a FitsChan", () => {
  const columns = {
    byte: new Uint8Array([0, 7, 255]),
    short: new Int16Array([-32768, 0, 32767]),
    int: new Int32Array([-2147483648, 0, 2147483647]),
    long: new BigInt64Array([-(2n ** 63n), 2n ** 53n + 1n, 2n ** 63n - 1n]),
    float: new Float32Array([1.5, NaN, -2.25]),
    double: new Float64Array([0.1, NaN, -Number.MAX_VALUE]),
    string: ["one", "", "three"],
  };
  const table = new FitsTable();
  for (const [type, data] of Object.entries(columns)) {
    table.addColumn(type.toUpperCase(), type);
    table.putColumnData(type.toUpperCase(), data);
  }
  assert.equal(table.nrow, 3);
  assert.equal(table.ncolumn, 7);
  assert.deepEqual(table.columnNames().sort(), Object.keys(columns).map((t) => t.toUpperCase()).sort());

  const chan = new FitsChan();
  chan.putTable(table, "TYPES");
  const back = chan.getTables()["TYPES"];
  assert.ok(back instanceof FitsTable);
  for (const [type, data] of Object.entries(columns)) {
    const got = back.getColumnData(type.toUpperCase());
    assert.equal(got.constructor, data.constructor, type);
    assert.deepEqual(Array.from(got), Array.from(data), type);
  }
  back.removeColumn("STRING");
  assert.equal(back.ncolumn, 6);
});

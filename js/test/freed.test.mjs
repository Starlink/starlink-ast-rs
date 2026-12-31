// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Freeing: free() and using; a freed object called, throwing an Error, and
// passed, throwing a TypeError that names the parameter, each leaving the
// module working.

import { test } from "node:test";
import assert from "node:assert/strict";

import { AstError, FitsChan, FitsTable, Frame, FrameSet, Mapping, astVersion, toNative } from "../dist/index.js";
import { headerCards } from "./helpers.mjs";

/** Asserts that `call` throws an Error that is not the library's, and that the module still works. */
function throwsFreed(call) {
  assert.throws(call, (e) => e instanceof Error && !(e instanceof AstError));
  assert.ok(astVersion().startsWith("ast "));
  assert.deepEqual(Mapping.zoom(1, 2).tranPoint([1]), [2]);
}

/** Asserts that `call` throws the TypeError of a freed `param`, and that the module still works. */
function throwsFreedArgument(call, param) {
  assert.throws(call, (e) => e instanceof TypeError && e.message === `${param} has been freed`);
  throwsFreed(call);
}

test("a method called on a freed object throws", () => {
  const objects = {
    frame: new Frame(2),
    frameSet: new FrameSet(new Frame(2)),
    mapping: Mapping.zoom(2, 2),
    fitsChan: new FitsChan(),
    fitsTable: new FitsTable(),
  };
  for (const object of Object.values(objects)) {
    object.free();
  }
  throwsFreed(() => objects.frame.naxes);
  throwsFreed(() => objects.frame.format(1, 1));
  throwsFreed(() => objects.frameSet.tranPoint([1, 1]));
  throwsFreed(() => objects.frameSet.current);
  throwsFreed(() => objects.mapping.tran([new Float64Array(1), new Float64Array(1)]));
  throwsFreed(() => objects.mapping.get("Zoom"));
  throwsFreed(() => objects.fitsChan.cards());
  throwsFreed(() => objects.fitsTable.nrow);
});

test("using frees the object at the end of the block", () => {
  let kept;
  {
    using frame = new Frame(2);
    kept = frame;
    assert.equal(frame.naxes, 2);
  }
  throwsFreed(() => kept.naxes);

  const chan = new FitsChan();
  chan.putCards(headerCards("crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head"));
  {
    using frameSet = chan.read();
    kept = frameSet;
    assert.equal(frameSet.nin, 2);
  }
  throwsFreed(() => kept.nin);
});

test("a second free, and the end of a using block whose object was freed in it, do nothing", () => {
  const objects = [new Frame(2), new FrameSet(new Frame(2)), Mapping.zoom(2, 2), new FitsChan(), new FitsTable()];
  for (const object of objects) {
    object.free();
    object.free();
    object[Symbol.dispose]();
    throwsFreed(() => object.class);
  }
  assert.doesNotThrow(() => {
    using frame = new Frame(2);
    frame.free();
  });
  assert.deepEqual(Mapping.zoom(1, 2).tranPoint([1]), [2]);
});

test("a freed object passed as an argument is a TypeError naming the parameter", () => {
  const freed = () => {
    const objects = {
      frame: new Frame(2),
      frameSet: new FrameSet(new Frame(2)),
      mapping: Mapping.zoom(2, 2),
      fitsChan: new FitsChan(),
      fitsTable: new FitsTable(),
    };
    for (const object of Object.values(objects)) {
      object.free();
    }
    return objects;
  };
  const live = Mapping.zoom(2, 2);
  const frameSet = new FrameSet(new Frame(2));
  const chan = new FitsChan();

  throwsFreedArgument(() => new FrameSet(freed().frame), "frame");
  throwsFreedArgument(() => Frame.compound(freed().frame, new Frame(1)), "a");
  throwsFreedArgument(() => Frame.compound(new Frame(1), freed().frameSet), "b");
  throwsFreedArgument(() => Frame.flux(1, freed().frame), "specFrame");
  throwsFreedArgument(() => Frame.specFlux(freed().frame, Frame.flux()), "spec");
  throwsFreedArgument(() => Frame.specFlux(Frame.spec(), freed().frame), "flux");
  throwsFreedArgument(() => Mapping.series(freed().mapping, live), "a");
  throwsFreedArgument(() => Mapping.series(live, freed().mapping), "b");
  throwsFreedArgument(() => Mapping.parallel(live, freed().frameSet), "b");
  throwsFreedArgument(() => frameSet.addFrame("base", freed().mapping, new Frame(2)), "map");
  throwsFreedArgument(() => frameSet.addFrame("base", live, freed().frame), "frame");
  throwsFreedArgument(() => frameSet.remapFrame("base", freed().mapping), "map");
  throwsFreedArgument(() => frameSet.convert(freed().frame), "to");
  throwsFreedArgument(() => frameSet.findFrame(freed().frameSet), "template");
  throwsFreedArgument(() => toNative(freed().mapping), "obj");
  throwsFreedArgument(() => chan.write(freed().frameSet), "obj");
  throwsFreedArgument(() => chan.putTable(freed().fitsTable, "T"), "table");
  throwsFreedArgument(() => chan.putTables({ T: freed().fitsTable }), 'tables["T"]');
  throwsFreedArgument(() => new FitsTable(freed().fitsChan), "header");

  assert.deepEqual(live.tranPoint([1, 1]), [2, 2]);
  assert.equal(frameSet.nframe, 1);
  assert.deepEqual(chan.cards(), []);
  assert.deepEqual(Object.keys(chan.getTables()), []);
});

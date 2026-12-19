// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Plot and SvgGrf: a grid drawn to SVG as the library draws it, every call a
// JavaScript backend receives, a backend's errors thrown as they were raised,
// and a Plot as a FrameSet, Frame and Mapping.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { AstError, FitsChan, Frame, FrameSet, Mapping, Plot, SvgGrf, fromNative, toNative } from "../dist/index.js";
import { headerCards } from "./helpers.mjs";
import { RecordingGrf } from "./recording.mjs";

// The aitoff case of crates/starlink-ast/tests/fixtures/plot/cases.txt.
const AITOFF = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/aitoff.head";
const GRAPHBOX = [0.1, 0.1, 0.9, 0.9];
const BASEBOX = [10, -10, 300, 280];
const SETTINGS = "Grid=1,tickall=0,border=1,tol=0.001";

/** A file of js/test/expected/plot/. */
function expectedFile(name) {
  return readFileSync(new URL(`expected/plot/${name}`, import.meta.url), "utf8");
}

/** The calls the library makes drawing the aitoff grid. */
const AITOFF_CALLS = JSON.parse(expectedFile("aitoff.calls.json"));

/** The Plot of the aitoff case. */
function aitoffPlot() {
  const chan = new FitsChan();
  chan.putCards(headerCards(AITOFF));
  return new Plot(chan.read(), GRAPHBOX, BASEBOX, SETTINGS);
}

/** Calls as JSON writes them: an undefined argument as null. */
function asJson(calls) {
  return JSON.parse(JSON.stringify(calls));
}

/** Asserts that a fresh RecordingGrf records the whole aitoff grid from `plot`. */
function drawsTheWholeGrid(plot) {
  const grf = new RecordingGrf();
  plot.grid(grf);
  assert.deepEqual(asJson(grf.calls), AITOFF_CALLS);
}

test("an SVG grid is the library's, byte for byte", () => {
  const svg = new SvgGrf();
  aitoffPlot().grid(svg);
  assert.equal(svg.finish(), expectedFile("aitoff.svg"));
});

test("an SvgGrf with subpixel writes positions to a hundredth of a pixel", () => {
  const positions = (subpixel) => {
    const svg = new SvgGrf({ subpixel });
    aitoffPlot().grid(svg);
    return [...svg.finish().matchAll(/points="([^"]*)"/g)].flatMap((m) => m[1].trim().split(/[ ,]/));
  };
  assert.ok(positions(false).every((p) => /^-?\d+$/.test(p)));
  const fine = positions(true);
  assert.ok(fine.every((p) => /^-?\d+(\.\d{1,2})?$/.test(p)));
  assert.ok(fine.some((p) => p.includes(".")));
  assert.throws(() => new SvgGrf({ subpixel: 1 }), (e) => e instanceof TypeError && /subpixel/.test(e.message));
});

test("every backend call crosses as the library makes it", () => {
  drawsTheWholeGrid(aitoffPlot());
});

test("a throwing backend leaves the plot usable", () => {
  const plot = aitoffPlot();
  const raised = new Error("raised by the backend");
  class Throwing extends RecordingGrf {
    line(x, y) {
      super.line(x, y);
      if (this.calls.filter((call) => call[0] === "line").length === 5) {
        throw raised;
      }
    }
  }
  assert.throws(() => plot.grid(new Throwing()), (e) => e === raised);
  drawsTheWholeGrid(plot);
});

test("each method the grid calls may throw", async (t) => {
  // cap's errors are thrown after drawing, which a test of their own shows.
  const methods = [...new Set(AITOFF_CALLS.map((call) => call[0]))].filter((name) => name !== "cap");
  assert.deepEqual(methods.toSorted(), ["charHeight", "line", "scales", "text", "textExtent"]);
  for (const method of methods) {
    await t.test(method, () => {
      const plot = aitoffPlot();
      const raised = new Error(`raised by ${method}`);
      const grf = new RecordingGrf();
      grf[method] = () => {
        throw raised;
      };
      assert.throws(() => plot.grid(grf), (e) => e === raised);
      drawsTheWholeGrid(plot);
    });
  }
});

test("a backend that uses the plot being drawn", () => {
  const plot = aitoffPlot();
  class Reentrant extends RecordingGrf {
    line(x, y) {
      super.line(x, y);
      plot.get("Title");
    }
  }
  assert.throws(
    () => plot.grid(new Reentrant()),
    (e) => e instanceof Error && !(e instanceof AstError) && /recursive use/.test(e.message),
  );
  drawsTheWholeGrid(plot);
});

test("a backend missing a method is a TypeError", () => {
  const grf = new RecordingGrf();
  grf.textExtent = undefined;
  assert.throws(() => aitoffPlot().grid(grf), (e) => e instanceof TypeError && /textExtent/.test(e.message));
  assert.equal(grf.calls.length, 0);
  assert.throws(() => aitoffPlot().grid(42), (e) => e instanceof TypeError && /grf/.test(e.message));
});

test("a wrong return shape is a TypeError", () => {
  class Short extends RecordingGrf {
    charHeight() {
      super.charHeight();
      return [1];
    }
  }
  assert.throws(() => aitoffPlot().grid(new Short()), (e) => e instanceof TypeError && /charHeight/.test(e.message));
  class NoBox extends RecordingGrf {
    textExtent(...args) {
      super.textExtent(...args);
      return { x: [0, 1, 1] };
    }
  }
  assert.throws(() => aitoffPlot().grid(new NoBox()), (e) => e instanceof TypeError && /textExtent/.test(e.message));
});

test("cap throwing is thrown after drawing", () => {
  const raised = new Error("raised by cap");
  class CapThrows extends RecordingGrf {
    cap() {
      throw raised;
    }
  }
  assert.throws(() => aitoffPlot().grid(new CapThrows()), (e) => e === raised);
});

test("NaN text boxes do not stop the drawing", () => {
  // The library takes a box of NaN corners as it takes any box: the grid
  // is drawn to the end, and the Plot draws as before afterwards.
  class NaNText extends RecordingGrf {
    textExtent(...args) {
      super.textExtent(...args);
      return { x: [NaN, NaN, NaN, NaN], y: [NaN, NaN, NaN, NaN] };
    }
  }
  const plot = aitoffPlot();
  const grf = new NaNText();
  plot.grid(grf);
  assert.ok(grf.calls.some((call) => call[0] === "text"));
  drawsTheWholeGrid(plot);
});

test("a zero character height is the library's error", () => {
  class Flat extends RecordingGrf {
    charHeight() {
      super.charHeight();
      return [0, 0];
    }
  }
  // The library asks for the height once it has drawn the curves, before
  // the first label.
  const plot = aitoffPlot();
  assert.throws(
    () => plot.grid(new Flat()),
    (e) =>
      e instanceof AstError &&
      e.code === "AST__GRFER" &&
      e.message === "astGQch: Returned text heights are 0 and 0 but zero is illegal!",
  );
  drawsTheWholeGrid(plot);
});

test("an SvgGrf draws the grids of two Plots in turn", () => {
  const first = aitoffPlot();
  const chan = new FitsChan();
  chan.putCards(headerCards(AITOFF));
  const second = new Plot(chan.read(), [0.3, 0.2, 0.7, 0.8], BASEBOX, `${SETTINGS},Colour(grid)=2`);
  const elements = (svg) => {
    const counts = {};
    for (const [, name] of svg.matchAll(/<(polyline|polygon|text)\b/g)) {
      counts[name] = (counts[name] ?? 0) + 1;
    }
    return counts;
  };
  const alone = (plot) => {
    const svg = new SvgGrf();
    plot.grid(svg);
    return elements(svg.finish());
  };
  const both = new SvgGrf();
  first.grid(both);
  second.grid(both);
  const [a, b, ab] = [alone(first), alone(second), elements(both.finish())];
  assert.deepEqual(ab, { polyline: a.polyline + b.polyline, polygon: a.polygon + b.polygon, text: a.text + b.text });
});

test("an SvgGrf is spent by finish", () => {
  const plot = aitoffPlot();
  const svg = new SvgGrf();
  plot.grid(svg);
  plot.grid(svg);
  assert.ok(svg.finish().startsWith("<"));
  assert.throws(() => plot.grid(svg), (e) => e instanceof TypeError && /finished/.test(e.message));
  assert.throws(() => svg.finish(), (e) => e instanceof TypeError && /finished/.test(e.message));
});

test("freed plot and freed SvgGrf", () => {
  const plot = aitoffPlot();
  const svg = new SvgGrf();
  plot.free();
  assert.throws(() => plot.grid(svg), (e) => e instanceof Error && !(e instanceof AstError));
  svg.free();
  assert.throws(() => aitoffPlot().grid(svg), (e) => e instanceof TypeError && e.message === "grf has been freed");
});

test("get with a backend asks it", () => {
  // Gap's default comes from the grid the backend's scales lay out; for
  // this grid they change nothing, so the calls show where it was asked.
  const plot = aitoffPlot();
  const grf = new RecordingGrf();
  assert.equal(plot.get("Gap(1)", grf), plot.get("Gap(1)"));
  assert.deepEqual(grf.calls, [["cap", "scales", 1], ["scales"]]);
  const raised = new Error("raised by scales");
  class ScalesThrows extends RecordingGrf {
    scales() {
      throw raised;
    }
  }
  assert.throws(() => plot.get("Gap(1)", new ScalesThrows()), (e) => e === raised);
  const svg = new SvgGrf();
  assert.equal(plot.get("Gap(1)", svg), plot.get("Gap(1)"));
});

test("a Plot reads and writes as Native text", () => {
  const plot = aitoffPlot();
  const text = toNative(plot);
  const read = fromNative(text);
  assert.ok(read instanceof Plot);
  assert.equal(read.class, "Plot");
  for (const ancestor of ["FrameSet", "Frame", "Mapping"]) {
    assert.ok(read.isA(ancestor), ancestor);
  }
  assert.equal(toNative(read), text);
});

test("a Plot is a FrameLike and a MappingLike", () => {
  const plot = aitoffPlot();
  const before = toNative(plot);
  const frameset = new FrameSet(plot);
  const series = Mapping.series(plot, Mapping.unit(2));
  const again = new Plot(plot, GRAPHBOX, BASEBOX);
  assert.equal(frameset.class, "FrameSet");
  assert.equal(frameset.nframe, plot.nframe);
  // A Plot's own transform normalizes its outputs, as the C library's does;
  // a Mapping holding it transforms as its Mapping from base to current.
  const pixel = [0.5, 0.5];
  assert.deepEqual(series.tranPoint(pixel), plot.mapping("base", "current").tranPoint(pixel));
  assert.equal(again.class, "Plot");
  assert.equal(toNative(plot), before);
});

test("Plot's FrameSet methods keep its clip Frame", () => {
  // Frames GRAPHICS, GRID, the sky, and a copy of GRID, current. Removing
  // the sky moves the copy, and its clip, to Frame 3.
  const withCopy = () => {
    const plot = aitoffPlot();
    plot.addFrame(2, Mapping.unit(2), new Frame(2, "Domain=COPY"));
    return plot;
  };
  const removed = withCopy();
  removed.clip(4, [50, 50], [200, 200]);
  removed.removeFrame(3);
  const shorter = withCopy();
  shorter.removeFrame(3);
  shorter.clip(3, [50, 50], [200, 200]);
  const drawn = [removed, shorter].map((plot) => {
    const svg = new SvgGrf();
    plot.grid(svg);
    return { svg: svg.finish(), box: plot.boundingBox() };
  });
  assert.equal(removed.nframe, 3);
  assert.equal(drawn[0].svg, drawn[1].svg);
  assert.deepEqual(drawn[0].box, drawn[1].box);
  const unclipped = withCopy();
  unclipped.removeFrame(3);
  const svg = new SvgGrf();
  unclipped.grid(svg);
  assert.notEqual(svg.finish(), drawn[0].svg);
});

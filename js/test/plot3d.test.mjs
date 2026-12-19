// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Plot3D: every call a JavaScript 3-D backend receives, a backend's errors
// thrown as they were raised, the FrameSet methods through Plot3D's own, and
// a Plot3D's object arguments copied.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  AstError,
  Camera,
  CanvasGrf,
  FitsChan,
  Frame,
  FrameSet,
  Mapping,
  Orbit,
  Plot,
  Plot3D,
  Scene,
  SvgGrf,
  Window,
  fromNative,
  legibleScale,
  toNative,
} from "../dist/index.js";
import { FakeContext2D } from "./fake_context.mjs";
import { assertReadmeFunction, headerCards } from "./helpers.mjs";
import { RecordingGrf, RecordingGrf3D } from "./recording.mjs";

// A sky and spectral cube, drawn in the unit cube as the plotter draws one.
const CUBE = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/skyspec3d.head";
const GRAPHBOX = [0, 0, 0, 1, 1, 1];
const BASEBOX = [0.5, 0.5, 0.5, 100.5, 100.5, 100.5];

/** The calls the library makes drawing the cube's grid. */
const CUBE_CALLS = JSON.parse(readFileSync(new URL("expected/plot/cube.calls3d.json", import.meta.url), "utf8"));

/** The cube's FrameSet. */
function cubeFrameSet() {
  const chan = new FitsChan();
  chan.putCards(headerCards(CUBE));
  return chan.read();
}

/** The cube's Plot3D. */
function cubePlot() {
  return new Plot3D(cubeFrameSet(), GRAPHBOX, BASEBOX);
}

/** Calls as JSON writes them: an undefined argument as null. */
function asJson(calls) {
  return JSON.parse(JSON.stringify(calls));
}

/** That `plot` draws the cube's whole grid, call for call. */
function drawsTheWholeGrid(plot) {
  const grf = new RecordingGrf3D();
  plot.grid(grf);
  assert.deepEqual(asJson(grf.calls), CUBE_CALLS);
}

test("every 3-D backend call crosses as the library makes it", () => {
  drawsTheWholeGrid(cubePlot());
});

test("a throwing 3-D backend leaves the Plot3D usable", () => {
  const plot = cubePlot();
  const raised = new Error("raised by the backend");
  class Throwing extends RecordingGrf3D {
    line(x, y, z) {
      super.line(x, y, z);
      if (this.calls.filter((call) => call[0] === "line").length === 5) {
        throw raised;
      }
    }
  }
  assert.throws(() => plot.grid(new Throwing()), (e) => e === raised);
  drawsTheWholeGrid(plot);
});

test("a 3-D backend is checked before drawing", () => {
  const plot = cubePlot();
  // A 2-D backend has the 3-D methods' names; the first answer of the wrong
  // shape stops it.
  assert.throws(() => plot.grid(new RecordingGrf()), (e) => e instanceof TypeError && /charHeight/.test(e.message));
  assert.throws(() => plot.grid({ line() {} }), (e) => e instanceof TypeError && /no method mark/.test(e.message));
  const noExtent = new RecordingGrf3D();
  noExtent.textExtent = undefined;
  assert.throws(() => plot.grid(noExtent), (e) => e instanceof TypeError && /textExtent/.test(e.message));
  class ShortBox extends RecordingGrf3D {
    textExtent(...args) {
      const box = super.textExtent(...args);
      return { x: box.x, y: box.y, z: box.z };
    }
  }
  assert.throws(() => plot.grid(new ShortBox()), (e) => e instanceof TypeError && /baseline/.test(e.message));
  class TwoHeights extends RecordingGrf3D {
    charHeight() {
      return [0.02, 0.02];
    }
  }
  assert.throws(() => plot.grid(new TwoHeights()), (e) => e instanceof TypeError && /charHeight/.test(e.message));
  drawsTheWholeGrid(plot);
});

test("a 3-D backend that uses the Plot3D being drawn is refused", () => {
  const plot = cubePlot();
  class Reentrant extends RecordingGrf3D {
    line(x, y, z) {
      super.line(x, y, z);
      plot.get("Title");
    }
  }
  assert.throws(() => plot.grid(new Reentrant()), /recursive use/);
  drawsTheWholeGrid(plot);
});

test("Plot3D's setCurrent goes through its override", () => {
  const plot = cubePlot();
  const current = plot.current;
  plot.current = plot.base;
  plot.current = current;
  drawsTheWholeGrid(plot);
});

test("text and mark on a Plot3D", () => {
  const plot = cubePlot();
  // The centre of the cube, in the current Frame.
  const centre = plot.tranPoint([0.5, 0.5, 0.5]);
  const grf = new RecordingGrf3D();
  plot.text(grf, "M31", centre, [0, 1, 0], "CC");
  assert.deepEqual(
    grf.calls.filter((call) => call[0] === "text").map((call) => [call[1], call[3]]),
    [["M31", "CC"]],
  );
  const marks = new RecordingGrf3D();
  plot.mark(marks, centre.map((v) => Float64Array.of(v)), 3);
  const [mark] = marks.calls.filter((call) => call[0] === "mark");
  assert.equal(mark[4], 3);
  assert.equal(mark[5].length, 3);
  assert.throws(() => plot.text(grf, "M31", centre, [0, 1], "CC"), RangeError);
  assert.throws(() => plot.mark(marks, [Float64Array.of(0.5)], 3), RangeError);
  assert.equal(typeof plot.border(new RecordingGrf3D()), "boolean");
});

test("new Plot(plot3d) is refused as C refuses it", () => {
  // A Plot is made of a Plot's Frames on the Plot's base Frame, which must
  // be 2-D; a Plot3D's is its 3-D graphics Frame.
  const plot3d = cubePlot();
  assert.throws(
    () => new Plot(plot3d, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 100.5, 100.5]),
    (e) => e instanceof AstError && e.code === "AST__NAXIN",
  );
  drawsTheWholeGrid(plot3d);
});

test("a Plot3D is a Plot, a FrameSet, a Frame and a Mapping", () => {
  const plot = cubePlot();
  assert.equal(plot.class, "Plot3D");
  for (const name of ["Plot", "FrameSet", "Frame", "Mapping"]) {
    assert.ok(plot.isA(name), name);
  }
  const read = fromNative(toNative(plot));
  assert.ok(read instanceof Plot3D);
  drawsTheWholeGrid(read);
  assert.equal(new FrameSet(plot).nframe, plot.nframe);
  assert.equal(Mapping.series(plot, Mapping.unit(3)).nin, 3);
  assert.ok(plot.simplify() instanceof Plot3D);
  assert.ok(plot.copy() instanceof Plot3D);
});

test("Plot and Plot3D copy their object arguments", () => {
  const frameSet = cubeFrameSet();
  const plot3d = new Plot3D(frameSet, GRAPHBOX, BASEBOX);
  frameSet.free();
  drawsTheWholeGrid(plot3d);

  const frame = new Frame(3, "Domain=COPY");
  const map = Mapping.unit(3);
  plot3d.addFrame("current", map, frame);
  frame.free();
  map.free();
  assert.equal(plot3d.frameAttr("current", "Domain"), "COPY");

  const copy = new Plot3D(plot3d, GRAPHBOX, BASEBOX);
  plot3d.free();
  assert.equal(copy.frameAttr("current", "Domain"), "COPY");

  const plot = new Plot(new Frame(2), [0.1, 0.1, 0.9, 0.9], [0, 0, 1, 1]);
  const curve = Mapping.matrix(1, 2, [1, 1]); // the diagonal, t to (t, t)
  const grf = new RecordingGrf();
  plot.genCurve(grf, curve);
  curve.free();
  assert.ok(grf.calls.some((call) => call[0] === "line"));
  assert.throws(() => plot.genCurve(grf, curve), (e) => e instanceof TypeError && /map/.test(e.message));
});

/** A file of js/test/expected/plot/. */
function expectedFile(name) {
  return readFileSync(new URL(`expected/plot/${name}`, import.meta.url), "utf8");
}

/** The cube's grid recorded in a Scene at the legible scale of its automatic view. */
function cubeScene() {
  const auto = Orbit.auto([0, 0, 0], [1, 1, 1]);
  const scene = new Scene(legibleScale(auto.window));
  cubePlot().grid(scene);
  return { scene, ...auto };
}

/** The SVG of `scene` seen through `camera` and `window`, 600 by 450, as the plotter draws it. */
function projected(scene, camera, window) {
  const svg = new SvgGrf({ width: 600, height: 450 });
  scene.project(camera, window, svg, { pageWidth: 600, pageHeight: 450, erase: false, screenAlignedText: true });
  return svg.finish();
}

test("a projected scene is the library's SVG", () => {
  const { scene, orbit, window, center } = cubeScene();
  assert.ok(scene.length > 0);
  assert.equal(projected(scene, orbit.camera(center), window), expectedFile("cube.svg"));
});

test("a scene projects across a canvas through CanvasGrf with unitSquare", () => {
  const { scene, orbit, window, center } = cubeScene();
  const context = new FakeContext2D(600, 450);
  const grf = new CanvasGrf(context, { unitSquare: true });
  scene.project(orbit.camera(center), window, grf, {
    pageWidth: 600,
    pageHeight: 450,
    erase: false,
    screenAlignedText: true,
  });
  for (const [x, y] of [...context.named("moveTo"), ...context.named("lineTo")]) {
    assert.ok(x >= 0 && x <= 600 && y >= 0 && y <= 450, `${x}, ${y}`);
  }
  const xs = context.named("lineTo").map(([x]) => x);
  assert.ok(Math.max(...xs) - Math.min(...xs) > 300);
  assert.ok(context.named("fillText").length >= 10);
});

test("turning is projecting again", () => {
  const { scene, orbit, window, center } = cubeScene();
  const length = scene.length;
  const first = projected(scene, orbit.camera(center), window);
  const turned = orbit.withAzimuth(orbit.azimuth + 30);
  assert.equal(turned.azimuth, Math.fround(orbit.azimuth + 30)); // kept in single precision
  assert.equal(turned.elevation, orbit.elevation);
  assert.notEqual(projected(scene, turned.camera(center), window), first);
  assert.equal(scene.length, length);
  // An orbit's with methods make a new orbit.
  assert.equal(orbit.withElevation(10).elevation, 10);
  assert.equal(orbit.withDistance(7).distance, 7);
  assert.equal(orbit.withPerspective(!orbit.perspective).perspective, !orbit.perspective);
  assert.equal(projected(scene, orbit.camera(center), window), first);
});

test("a scene projects through a JavaScript backend", () => {
  const { scene, orbit, window, center } = cubeScene();
  const grf = new RecordingGrf();
  scene.project(orbit.camera(center), window, grf);
  assert.ok(grf.calls.some((call) => call[0] === "line"));
  assert.ok(grf.calls.some((call) => call[0] === "text"));
});

test("a camera with eye at target is an AstError", () => {
  assert.throws(
    () => new Camera([0, 0, 0], [0, 0, 0], [0, 1, 0], 1),
    (e) => e instanceof AstError && e.code === "AST__GRFER",
  );
  assert.throws(() => new Camera([0, 0, 1], [0, 0, 0], [0, 1]), RangeError);
});

test("a camera projects, and a window fits what it sees", () => {
  const camera = new Camera([0, 0, 10], [0, 0, 0], [0, 1, 0], 10);
  // The target is the centre of the screen (one coordinate may be -0).
  const [x, y] = camera.project([0, 0, 0]);
  assert.ok(x === 0 && y === 0, `${x}, ${y}`);
  assert.equal(camera.project([0, 0, 10]), null);
  const window = Window.fit(camera, [-1, -1, -1], [1, 1, 1]);
  assert.ok(window.x1 < 0 && window.x2 > 0 && window.y1 < 0 && window.y2 > 0);
  const half = window.scaled(0.5);
  assert.ok(Math.abs(half.x2 - half.x1 - (window.x2 - window.x1) / 2) < 1e-6);
  // A box in the plane through the eye has no corner the camera projects.
  assert.equal(Window.fit(camera, [-1, -1, 10], [1, 1, 10]), null);
  assert.ok(legibleScale(window) > 0);
  assert.throws(() => new Scene(0), RangeError);
  assert.throws(() => new Scene(Number.NaN), RangeError);
});

test("a freed or wrong camera or window is a TypeError naming it", () => {
  const { scene, orbit, window, center } = cubeScene();
  const camera = orbit.camera(center);
  assert.throws(() => scene.project(window, window, new RecordingGrf()), (e) => e instanceof TypeError && /camera/.test(e.message));
  assert.throws(() => scene.project(camera, camera, new RecordingGrf()), (e) => e instanceof TypeError && /window/.test(e.message));
  camera.free();
  assert.throws(() => scene.project(camera, window, new RecordingGrf()), (e) => e instanceof TypeError && /camera has been freed/.test(e.message));
  assert.throws(() => Window.fit(camera, [0, 0, 0], [1, 1, 1]), (e) => e instanceof TypeError && /camera/.test(e.message));
});

test("a Scene is not drawn into while it is projected", () => {
  const { scene, orbit, window, center } = cubeScene();
  const plot = cubePlot();
  class DrawsIntoTheScene extends RecordingGrf {
    line(x, y) {
      super.line(x, y);
      plot.grid(scene);
    }
  }
  assert.throws(() => scene.project(orbit.camera(center), window, new DrawsIntoTheScene()), /Scene/);
  assert.equal(projected(scene, orbit.camera(center), window), expectedFile("cube.svg"));
});

// The README's cubeGrid, a cube's grid seen from a viewpoint, less its types;
// "the README's cubeGrid is the one tested" holds the two together.
function cubeGrid(fs, nx, ny, nz,
                  azimuth, elevation, width) {
  using plot = new Plot3D(fs, [0, 0, 0, 1, 1, 1], [0.5, 0.5, 0.5, nx + 0.5, ny + 0.5, nz + 0.5], "Grid=1");
  const auto = Orbit.auto([0, 0, 0], [1, 1, 1]);
  using orbit = auto.orbit, window = auto.window;
  using scene = new Scene(legibleScale(window));
  plot.grid(scene);
  using turned = orbit.withAzimuth(azimuth), raised = turned.withElevation(elevation);
  using camera = raised.camera(auto.center);
  const height = Math.round(width * (window.y2 - window.y1) / (window.x2 - window.x1));
  using svg = new SvgGrf({ width, height });
  scene.project(camera, window, svg, { pageWidth: width, pageHeight: height });
  return svg.finish();
}

test("the README's cubeGrid draws the cube from where it is asked", () => {
  const fs = cubeFrameSet();
  const svg = cubeGrid(fs, 100, 100, 100, 30, 20, 600);
  // An image of the window's aspect ratio, 600 pixels wide.
  const { window } = Orbit.auto([0, 0, 0], [1, 1, 1]);
  const height = Math.round((600 * (window.y2 - window.y1)) / (window.x2 - window.x1));
  assert.match(svg, new RegExp(`<svg [^>]* width="600" height="${height}"`));
  assert.ok((svg.match(/<polyline/g) ?? []).length > 100);
  assert.ok((svg.match(/<text/g) ?? []).length > 10);
  // The viewpoint is the one asked for.
  assert.notEqual(cubeGrid(fs, 100, 100, 100, 120, 20, 600), svg);
  assert.equal(cubeGrid(fs, 100, 100, 100, 30, 20, 600), svg);
});

test("the README's cubeGrid is the one tested", () => {
  assertReadmeFunction(cubeGrid);
});

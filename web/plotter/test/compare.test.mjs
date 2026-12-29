// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The page's drawing Worker, the bundled script the page runs, against
// tools/oracle_fixtures/fits_plotter_probe.c, which runs the steps of
// fplottest.f on the C library and writes fixtures/; and the page's own
// behaviour: its size checks, its 3-D grid and its projections.
//
// Each fixture holds the output text, or a first line ERROR and then the
// message lines of the reply's error field.
//
// The cube's grid is a Plot3D, while the probe's svg fixture is C's 2-D Plot
// of the header's first two axes, so the comparison with C covers the cube's
// fits and ast; "the cube's svg is the library's" checks its grid against
// js/test/expected/plot/plotter_cube.svg, which
// crates/ast-js/tests/expected_plot.rs draws natively, with every position
// to within the hundredth of a pixel it is written to.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { Orbit, initSync } from "../../../js/dist/index.js";
import { assertPoints } from "../../../js/test/helpers.mjs";
import { example, examples, repoText, startWorker } from "./harness.mjs";

initSync(readFileSync(new URL("../../../js/dist/wasm/ast_js_bg.wasm", import.meta.url)));

const ROTATION_INVERSE =
  "the heliographic 3x3 rotation MatrixMap: C's inverse values IM0, IM6 and IM8 differ from " +
  "the forward matrix's transpose by 1 to 2 ULP, the port's are the transpose exactly";

/**
 * Outputs that do not match the C library yet: the case, the output and the
 * reason. Each is a port defect found by this comparison, recorded in
 * PLAN.md; "exclusions still differ" fails when one starts to match.
 */
const PLOTTER_EXCLUDED = [
  ["solar", "ast", ROTATION_INVERSE],
  ["solar_version_a", "ast", ROTATION_INVERSE],
  ["solar_version_pixel", "ast", ROTATION_INVERSE],
];

/**
 * Outputs compared with the C library only to the rounding error of the
 * latitude of the native pole, by `assertRelaxed`: the case and the output.
 *
 * All are of the examples AITOFF and HPX, which have the same reference
 * position. An atan2 gives the latitude of their native pole, and the port of
 * musl's in WebAssembly gives a value one unit in the last place from that of
 * the platforms' maths libraries, which is the correctly rounded one. The
 * elements of the FrameSet's rotation matrix then differ by up to 4, and a
 * curve along the seam of the projection is split at other points.
 * The library built natively matches C byte for byte
 * (crates/ast-js/tests/test_plotter_fixtures.rs). "relaxed outputs still
 * differ" fails when one matches here too.
 */
const WASM_ATAN2_RELAXED = [
  ["aitoff", "ast"],
  ["aitoff", "svg"],
  ["hpx", "ast"],
  ["hpx", "svg"],
  ["bad_version", "ast"],
  ["bad_plot_setting", "ast"],
  ["zero_naxis", "ast"],
];

const CUBE_IS_3D =
  "the probe draws the cube with C's 2-D Plot, which plots the first two axes of a Frame of " +
  "three; the page draws it as a Plot3D, compared with the library's drawing by " +
  '"the cube\'s svg is the library\'s"';

/**
 * Outputs not compared with the C library, with the reason: unlike
 * PLOTTER_EXCLUDED, these are not defects.
 */
const NOT_COMPARED = [["cube", "svg", CUBE_IS_3D]];

/** The arguments of a plot request at 600 by 600 pixels. */
function request(header, settings, fitschanSettings, version, pageLook = false) {
  return [header, settings, fitschanSettings, 600, 600, version, pageLook];
}

/** The text of a file in fixtures/. */
function fixtureFile(name) {
  return readFileSync(new URL(`fixtures/${name}`, import.meta.url), "utf8");
}

/** Every case the probe writes, with its inputs, as the probe makes them. */
function cases() {
  const all = examples().map((e) => [e.name.toLowerCase(), request(e.header, e.settings, "", e.version)]);
  const derive = (from, settings, fitschanSettings, version) => {
    const e = example(from);
    return request(e.header, settings ?? e.settings, fitschanSettings, version);
  };
  all.push(["solar_version_a", derive("SOLAR", null, "", "A")]);
  all.push(["solar_version_pixel", derive("SOLAR", null, "", "$")]);
  all.push(["bad_version", derive("AITOFF", null, "", "Z")]);
  all.push(["bad_plot_setting", derive("AITOFF", "Fred=1", "", " ")]);
  all.push(["bad_fitschan_setting", derive("AITOFF", null, "Encoding=nonsense", " ")]);
  all.push(["no_wcs", request("SIMPLE  =                    T\n", "", "", " ")]);
  // Headers the probe makes: AITOFF with no pixels and with a string
  // NAXIS1, and a ZoomMap in the Native encoding.
  const aitoff = example("AITOFF").settings;
  all.push(["zero_naxis", request(fixtureFile("zero_naxis.head"), aitoff, "", " ")]);
  all.push(["string_naxis1", request(fixtureFile("string_naxis1.head"), aitoff, "", " ")]);
  all.push(["native_zoommap", request(fixtureFile("native_zoommap.head"), "", "", " ")]);
  return all;
}

/** A fixture as an output: `{ text }`, or `{ error }` with its messages. */
function fixture(name, ext) {
  const text = fixtureFile(`${name}.${ext}`);
  if (text.startsWith("ERROR\n")) {
    return { error: text.slice("ERROR\n".length).replace(/\n$/, "") };
  }
  return { text };
}

/** A reply's outputs, each `{ text }` or `{ error }`. */
function outputs(reply) {
  assert.equal(reply.internal, undefined, reply.internal);
  return ["fits", "ast", "svg"].map((ext) => [
    ext,
    reply[ext] !== undefined ? { text: reply[ext] } : { error: reply[`${ext}Error`] },
  ]);
}

function show(output) {
  return output.text !== undefined ? output.text.slice(0, 2000) : `ERROR\n${output.error}`;
}

function same(a, b) {
  return a.text === b.text && a.error === b.error;
}

/** The outputs of a case that differ from the C library's, each shown. */
async function differences(worker, name, args) {
  const reply = await worker.plot(...args);
  return outputs(reply)
    .filter(([ext, got]) => !same(got, fixture(name, ext)))
    .map(([ext, got]) => [ext, `${name}.${ext}:\n--- page\n${show(got)}\n--- C\n${show(fixture(name, ext))}`]);
}

function listed(list, name, ext) {
  return list.some(([c, e]) => c === name && e === ext);
}

/** The numbers of `text`, and the text with each replaced by a `#`. */
function splitNumbers(text) {
  const NUMBER = /-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?/g;
  return { numbers: (text.match(NUMBER) ?? []).map(Number), rest: text.replace(NUMBER, "#") };
}

/**
 * The lines of an SVG document that are not polylines, and the polylines as
 * arrays of points, by the text of their element but for its points.
 */
function splitPolylines(svg) {
  const others = [];
  const polylines = new Map();
  for (const line of svg.split("\n")) {
    const points = /^ *<polyline .*points="([^"]*)"/.exec(line)?.[1];
    if (points === undefined) {
      others.push(line);
      continue;
    }
    const pen = line.replace(points, "");
    const polyline = points.trim().split(/\s+/).map((p) => p.split(",").map(Number));
    polylines.set(pen, [...(polylines.get(pen) ?? []), polyline]);
  }
  return { others, polylines };
}

/** The distance of the point `p` from the line between `a` and `b`. */
function distance(p, a, b) {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const square = dx * dx + dy * dy;
  const along = square === 0 ? 0 : ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / square;
  const t = Math.min(1, Math.max(0, along));
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
}

/** The lines from each point of `polylines` to the next. */
function segments(polylines) {
  return polylines.flatMap((points) => points.slice(1).map((b, i) => [points[i], b]));
}

/** Points along `polylines`, no more than a pixel apart. */
function pointsAlong(polylines) {
  return segments(polylines).flatMap(([a, b]) => {
    const n = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1])));
    return Array.from({ length: n + 1 }, (_, i) => [0, 1].map((k) => a[k] + ((b[k] - a[k]) * i) / n));
  });
}

/**
 * Asserts that two SVG documents show the same drawing: the same elements but
 * for the polylines, and polylines of each pen that nowhere lie more than a
 * pixel from the other document's, wherever each is split. A pixel is the
 * rounding of the positions, which are whole pixels.
 */
function assertSameDrawing(actual, expected) {
  const [a, e] = [splitPolylines(actual), splitPolylines(expected)];
  assert.deepEqual(a.others, e.others);
  assert.deepEqual([...a.polylines.keys()].sort(), [...e.polylines.keys()].sort());
  for (const [pen, polylines] of a.polylines) {
    for (const [from, to] of [
      [polylines, e.polylines.get(pen)],
      [e.polylines.get(pen), polylines],
    ]) {
      const lines = segments(to);
      // The segment close to one point is usually the one close to the next.
      let near = 0;
      const far = pointsAlong(from).filter((p) => {
        const close = ([s, t]) => distance(p, s, t) <= 1;
        if (close(lines[near])) {
          return false;
        }
        const found = lines.findIndex(close);
        near = Math.max(found, 0);
        return found < 0;
      });
      assert.deepEqual(far, [], `points more than a pixel from the other drawing, of ${pen}`);
    }
  }
}

/** Asserts that an output of WASM_ATAN2_RELAXED is C's but for rounding. */
function assertRelaxed(ext, actual, expected) {
  if (ext === "svg") {
    assertSameDrawing(actual, expected);
    return;
  }
  const [a, e] = [splitNumbers(actual), splitNumbers(expected)];
  assert.equal(a.rest, e.rest);
  assertPoints([a.numbers], [e.numbers], 4);
}

test("outputs match the C library", async () => {
  const all = cases();
  assert.equal(all.length, 18);
  const worker = startWorker();
  const failures = [];
  for (const [name, args] of all) {
    for (const [ext, shown] of await differences(worker, name, args)) {
      if (![PLOTTER_EXCLUDED, NOT_COMPARED, WASM_ATAN2_RELAXED].some((list) => listed(list, name, ext))) {
        failures.push(shown);
      }
    }
  }
  assert.deepEqual(failures, [], failures.join("\n\n"));
});

test("relaxed outputs match the C library but for rounding", async () => {
  const all = cases();
  const worker = startWorker();
  for (const [name, ext] of WASM_ATAN2_RELAXED) {
    const got = Object.fromEntries(outputs(await worker.plot(...all.find(([n]) => n === name)[1])))[ext];
    const want = fixture(name, ext);
    assert.ok(got.text !== undefined && want.text !== undefined, `${name}.${ext} is an error`);
    assertRelaxed(ext, got.text, want.text);
  }
});

test("relaxed outputs still differ", async () => {
  const all = cases();
  const worker = startWorker();
  for (const [name, ext] of WASM_ATAN2_RELAXED) {
    const differing = (await differences(worker, name, all.find(([n]) => n === name)[1])).map(([e]) => e);
    assert.ok(differing.includes(ext), `${name}.${ext} now matches C; remove it from WASM_ATAN2_RELAXED`);
  }
});

test("a relaxed output that differs by more than rounding does not match", () => {
  const ast = fixture("aitoff", "ast").text;
  assertRelaxed("ast", ast, ast);
  const m0 = "M0 = -0.8114748329086714";
  assert.ok(ast.includes(m0));
  assert.throws(() => assertRelaxed("ast", ast.replace(m0, "M0 = -0.811474832908672"), ast));
  assert.throws(() => assertRelaxed("ast", ast.replace("SkyFrame", "SpecFrame"), ast));

  const svg = fixture("hpx", "svg").text;
  assertRelaxed("svg", svg, svg);
  const line = svg.split("\n").find((l) => l.includes("<polyline"));
  assert.throws(() => assertRelaxed("svg", svg.replace(`${line}\n`, ""), svg));
  assert.throws(() => assertRelaxed("svg", svg, svg.replace(`${line}\n`, "")));
  const moved = line.replace(/(-?\d+),(-?\d+)/g, (_, x, y) => `${Number(x) + 3},${y}`);
  assert.throws(() => assertRelaxed("svg", svg.replace(line, moved), svg));
  assert.throws(() => assertRelaxed("svg", svg.replace("</text>", "x</text>"), svg));
});

test("exclusions still differ", async () => {
  const all = cases();
  const worker = startWorker();
  for (const [name, ext, reason] of PLOTTER_EXCLUDED) {
    const found = all.find(([n]) => n === name);
    assert.ok(found, `excluded case ${name} does not exist`);
    const differing = (await differences(worker, name, found[1])).map(([e]) => e);
    assert.ok(differing.includes(ext), `${name}.${ext} now matches C; remove it from PLOTTER_EXCLUDED (${reason})`);
  }
});

test("the page's svg places points to a hundredth of a pixel, C's in whole pixels", async () => {
  const positions = (svg) => [...svg.matchAll(/points="([^"]*)"/g)].flatMap((m) => m[1].trim().split(/[ ,]/));
  const aitoff = example("AITOFF");
  const worker = startWorker();
  const page = await worker.plot(...request(aitoff.header, aitoff.settings, "", aitoff.version, true));
  assert.ok(positions(page.svg).some((p) => /^-?\d+\.\d{1,2}$/.test(p)), page.svg);
  assert.ok(positions(page.svg).every((p) => /^-?\d+(\.\d{1,2})?$/.test(p)), page.svg);
  const c = await worker.plot(...request(aitoff.header, aitoff.settings, "", aitoff.version));
  assert.ok(positions(c.svg).every((p) => /^-?\d+$/.test(p)), c.svg);
});

test("a header with no wcs reports no object", async () => {
  const reply = await startWorker().plot(...request("SIMPLE  =                    T\n", "", "", " "));
  for (const [ext, got] of outputs(reply)) {
    assert.deepEqual(got, { error: "!!! No object read from file!!!" }, ext);
  }
});

test("markup in a title is escaped", async () => {
  const e = example("AITOFF");
  const reply = await startWorker().plot(...request(e.header, `${e.settings}, Title=a<b`, "", " "));
  assert.ok(reply.svg.includes(">a&lt;b</text>"), reply.svg);
});

test("absurd sizes are errors", async () => {
  const e = example("AITOFF");
  const worker = startWorker();
  const good = await worker.plot(...request(e.header, e.settings, "", " "));
  const range = "must be a whole number of pixels from 16 to 4096";
  const sizes = [
    [0, 600, `The image width ${range}, not 0.`],
    [-5, 600, `The image width ${range}, not -5.`],
    [600.5, 600, `The image width ${range}, not 600.5.`],
    [4097, 600, `The image width ${range}, not 4097.`],
    [1e12, 600, `The image width ${range}, not 1000000000000.`],
    [Number.NaN, 600, `The image width is not a number; it ${range}.`],
    [600, 15, `The image height ${range}, not 15.`],
    [0, -1, `The image width ${range}, not 0.\nThe image height ${range}, not -1.`],
  ];
  for (const [width, height, message] of sizes) {
    const reply = await worker.plot(e.header, e.settings, "", width, height, " ", false);
    assert.equal(reply.svg, undefined, `${width} by ${height}`);
    assert.equal(reply.svgError, message, `${width} by ${height}`);
    assert.equal(reply.fits, good.fits);
    assert.equal(reply.ast, good.ast);
  }
  const allowed = await worker.plot(e.header, e.settings, "", 16, 4096, " ", false);
  assert.ok(allowed.svg !== undefined, "16 by 4096 is allowed");
});

test("the examples file has the nine examples", () => {
  assert.deepEqual(
    examples().map((e) => e.name),
    ["AITOFF", "COBE", "HPX", "ORIGIN", "SCP", "SPEC2D", "SOLAR", "NCP", "CUBE"],
  );
});

/** The cube example plotted as the page plots it. */
function plotCube(worker) {
  const e = example("CUBE");
  return worker.plot(...request(e.header, e.settings, "", e.version, true));
}

/** The `font-size` of the SVG `<text>` element `line`. */
function fontSize(line) {
  const match = / font-size="(\d+)"/.exec(line);
  assert.ok(match, `font-size in ${line}`);
  return Number(match[1]);
}

function texts(svg) {
  return svg.split("\n").filter((line) => line.startsWith("<text"));
}

test("cube is 3-D and renders at the auto camera", async () => {
  const worker = startWorker();
  const reply = await plotCube(worker);
  assert.equal(reply.is3d, true);
  assert.equal(reply.orbit.length, 4);
  assert.ok(reply.svg.includes("<polyline"), reply.svg);
  // The label of the third, spectral, axis, which a 2-D plot of the first
  // two axes does not draw.
  assert.ok(reply.svg.includes(">Frequency (Hz)</text>"), reply.svg);
  // Text is drawn screen-aligned at the size it has facing the camera at its
  // depth, recorded at a legible scale, so every string is at least 10
  // pixels whichever way its face is turned.
  assert.ok(texts(reply.svg).length > 0, reply.svg);
  for (const line of texts(reply.svg)) {
    assert.ok(fontSize(line) >= 10, line);
  }
  // The cube sets no text size, so seen orthographically, where the size a
  // text has facing the camera does not depend on its depth, its labels on
  // faces turned every way are drawn at one size, within the rounding of
  // the backend's whole pixels.
  const [azimuth, elevation] = reply.orbit;
  const orthographic = await worker.project(azimuth, elevation, 1, false, 600, 600, true);
  const sizes = texts(orthographic.svg).map(fontSize);
  assert.ok(sizes.length > 2, orthographic.svg);
  assert.ok(Math.max(...sizes) - Math.min(...sizes) <= 1, String(sizes));
});

test("the cube's C svg is a 2-D grid", async () => {
  const c = fixture("cube", "svg").text;
  assert.ok(c.includes("<polyline"), c);
  assert.ok(c.includes(">Right ascension</text>"), c);
  assert.ok(!c.includes("Frequency"), c);
  const e = example("CUBE");
  const reply = await startWorker().plot(...request(e.header, e.settings, "", e.version));
  assert.notEqual(reply.svg, c);
});

/**
 * Asserts that two SVG documents match but for numbers that differ by a
 * hundredth: the text between the numbers byte for byte, and each number to
 * within 0.01.
 *
 * The page places points to a hundredth of a pixel. The library's maths
 * functions (sin, cos, asin, atan2) come from the platform's maths library
 * natively but from Rust's port of musl's in WebAssembly, and the two can
 * differ in the last bit, which moves a few positions across a rounding
 * boundary at a hundredth of a pixel. Font sizes, stroke widths and text
 * angles are whole numbers, so any difference in one is caught.
 */
function assertSvgToAHundredth(actual, expected) {
  const NUMBER = /-?\d+(?:\.\d+)?/g;
  const numbers = (svg) => (svg.match(NUMBER) ?? []).map(Number);
  assert.equal(actual.replace(NUMBER, "#"), expected.replace(NUMBER, "#"));
  const [a, e] = [numbers(actual), numbers(expected)];
  const far = a.flatMap((v, i) => (Math.abs(v - e[i]) > 0.01 + 1e-9 ? [`${v} for ${e[i]}`] : []));
  assert.deepEqual(far, []);
}

test("the cube's svg is the library's", async () => {
  const reply = await plotCube(startWorker());
  assertSvgToAHundredth(reply.svg, repoText("js/test/expected/plot/plotter_cube.svg"));
});

test("an svg differing by more than a hundredth is not the library's", () => {
  const svg = '<polyline points="1.5,2 3,4.25 "/><text font-size="14">x</text>';
  assertSvgToAHundredth(svg.replace("4.25", "4.26"), svg);
  assert.throws(() => assertSvgToAHundredth(svg.replace("4.25", "4.27"), svg));
  assert.throws(() => assertSvgToAHundredth(svg.replace('"14"', '"15"'), svg));
  assert.throws(() => assertSvgToAHundredth(svg.replace(">x<", ">y<"), svg));
});

test("project svg clamps the zoom", async () => {
  const worker = startWorker();
  const [azimuth, elevation, , perspective] = (await plotCube(worker)).orbit;
  const at = async (zoom) => (await worker.project(azimuth, elevation, zoom, perspective !== 0, 600, 600, true)).svg;
  assert.equal(await at(0), await at(0.2));
  assert.equal(await at(100), await at(10));
  assert.equal(await at(Number.NaN), await at(1));
  assert.equal(await at(Number.POSITIVE_INFINITY), await at(1));
  assert.notEqual(await at(2), await at(1));
});

test("NAXIS 3 with a 2-D frame stays 2-D", async () => {
  const e = example("AITOFF");
  const header = `NAXIS   =                    3\n${e.header}NAXIS3  =                   10\n`;
  const worker = startWorker();
  const reply = await worker.plot(...request(header, e.settings, "", e.version));
  assert.equal(reply.is3d, false);
  const plain = await worker.plot(...request(e.header, e.settings, "", e.version));
  assert.ok(plain.svg !== undefined, plain.svgError);
  assert.equal(reply.svg, plain.svg);
});

/** The width and height an SVG document declares. */
function svgSize(svg) {
  const attr = (name) => Number(new RegExp(` ${name}="(\\d+)"`).exec(svg)[1]);
  return [attr("width"), attr("height")];
}

test("the svg keeps the window's aspect", async () => {
  const worker = startWorker();
  const [azimuth, elevation, , perspective] = (await plotCube(worker)).orbit;
  // The cube's automatic window, whose aspect the page keeps, in the single
  // precision of its bounds.
  const { window } = Orbit.auto([0, 0, 0], [1, 1, 1]);
  const f = Math.fround;
  const aspect = Math.abs(f(f(window.x2 - window.x1) / f(window.y2 - window.y1)));
  for (const [width, height] of [
    [600, 600],
    [400, 600],
    [600, 100],
  ]) {
    const reply = await worker.project(azimuth, elevation, 1, perspective !== 0, width, height, true);
    // The largest box of the window's aspect within the image, to the
    // nearest pixel.
    const expected =
      width > aspect * height ? [Math.round(aspect * height), height] : [width, Math.round(width / aspect)];
    assert.deepEqual(svgSize(reply.svg), expected, `${width} by ${height}`);
  }
});

test("the page draws minus signs as minus signs", async () => {
  // Drawn as the page draws it, a negative label's minus sign is U+2212, as
  // long as a digit, and the hyphens of the title are left alone; drawn as
  // C's logging backend draws it, the sign is an ASCII hyphen, as in C's own
  // SVG.
  const worker = startWorker();
  const origin = example("ORIGIN");
  let svg = (await worker.plot(...request(origin.header, origin.settings, "", origin.version, true))).svg;
  assert.ok(svg.includes(">\u22120</text>"), svg);
  assert.ok(!svg.includes(">-0</text>"), svg);
  const aitoff = example("AITOFF");
  svg = (await worker.plot(...request(aitoff.header, aitoff.settings, "", aitoff.version, true))).svg;
  assert.ok(svg.includes(">\u221230</text>"), svg);
  assert.ok(svg.includes("Hammer-Aitoff"), svg);
  svg = (await worker.plot(...request(aitoff.header, aitoff.settings, "", aitoff.version, false))).svg;
  assert.ok(svg.includes(">-30</text>"), svg);
  assert.ok(!svg.includes("\u2212"), svg);
});

test("project after a 2-D plot is an error", async () => {
  const worker = startWorker();
  assert.equal((await plotCube(worker)).orbit.length, 4);
  assert.ok((await worker.project(30, 20, 1, true, 600, 600, true)).svg !== undefined);
  const e = example("AITOFF");
  const flat = await worker.plot(...request(e.header, e.settings, "", e.version));
  assert.ok(flat.svg !== undefined, flat.svgError);
  assert.equal(flat.is3d, false);
  assert.deepEqual(flat.orbit, []);
  for (const reply of [
    await worker.project(30, 20, 1, true, 600, 600, true),
    await startWorker().project(30, 20, 1, true, 600, 600, true),
  ]) {
    assert.equal(reply.svg, undefined);
    assert.equal(reply.error, "no 3-D scene has been plotted");
  }
});

test("project clamps the orbit", async () => {
  const worker = startWorker();
  await plotCube(worker);
  const at = async (elevation, zoom) => (await worker.project(30, elevation, zoom, true, 600, 600, true)).svg;
  assert.equal(await at(95, 1), await at(89, 1));
  assert.equal(await at(-95, 1), await at(-89, 1));
  assert.notEqual(await at(80, 1), await at(89, 1));
  assert.equal(await at(20, 0), await at(20, 0.2));
  assert.equal(await at(20, 100), await at(20, 10));
  assert.equal(await at(20, Number.NaN), await at(20, 1));
  assert.equal(await at(20, Number.POSITIVE_INFINITY), await at(20, 1));
});

test("project at the auto orbit equals the plot svg", async () => {
  const worker = startWorker();
  const reply = await plotCube(worker);
  const { orbit } = Orbit.auto([0, 0, 0], [1, 1, 1]);
  assert.deepEqual(reply.orbit, [orbit.azimuth, orbit.elevation, 1, orbit.perspective ? 1 : 0]);
  const [azimuth, elevation, zoom, perspective] = reply.orbit;
  const projected = await worker.project(azimuth, elevation, zoom, perspective !== 0, 600, 600, true);
  assert.equal(projected.svg, reply.svg);
});

test("project uses zoom and perspective", async () => {
  const worker = startWorker();
  await plotCube(worker);
  const at = async (zoom, perspective) => (await worker.project(30, 20, zoom, perspective, 600, 600, true)).svg;
  assert.notEqual(await at(2, true), await at(1, true));
  assert.notEqual(await at(1, false), await at(1, true));
});

test("each reply carries its request's id", async () => {
  // Two requests sent together, as the page needs to drop the reply to one
  // it has superseded.
  const worker = startWorker();
  await plotCube(worker);
  const [first, second] = await Promise.all([
    worker.project(30, 20, 1.5, true, 600, 600, true),
    worker.project(-60, 45, 0.5, false, 600, 600, true),
  ]);
  assert.notEqual(first.id, second.id);
  assert.ok(first.svg !== undefined && second.svg !== undefined);
  assert.notEqual(first.svg, second.svg);
});

test("a date axis draws, reading the clock", async () => {
  // The tick spacing of a date axis reads the clock, which a WebAssembly
  // build must reach through JavaScript.
  const header = repoText("crates/starlink-ast/tests/fixtures/wcsconv/inputs/timeplot.head");
  const reply = await startWorker().plot(header, "", "", 600, 600, " ", true);
  assert.equal(reply.internal, undefined, reply.internal);
  assert.match(reply.svg, />\d{4}-\d\d-\d\d</);
});

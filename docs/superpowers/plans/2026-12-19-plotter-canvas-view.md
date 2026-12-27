# Plotter Canvas View Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The browser plotter shows every grid through each of the npm package's backends, SVG and Canvas in 2-D and SVG, Canvas and WebGL in 3-D, with one switch that flicks between them.

**Architecture:** `CanvasGrf` gains `unitSquare`, under which graphics coordinates 0 to 1 span the canvas, so a projected scene lands on the whole canvas.
The Worker answers a new `canvas` request by drawing the kept grid with `CanvasGrf` on an `OffscreenCanvas` and transferring an `ImageBitmap`.
The page shows it on a `bitmaprenderer` canvas, keeps each drawn view until the grid or the view of it changes, and flicks between kept views without asking the Worker.

**Tech Stack:** TypeScript (`js/src`), plain JavaScript (`web/plotter`), Node's test runner, esbuild bundles via `tools/build_plotter.sh`.

**Spec:** `docs/superpowers/specs/2026-12-19-plotter-canvas-view-design.md`, which extends `docs/superpowers/specs/2026-12-19-js-plot-design.md`.

## Global Constraints

- Work on branch `u/timj/js-api-10-canvas`. Never push. Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` and nothing after it.
- Run cargo, git commits and the build scripts under `env -u CC -u CFLAGS -u LDFLAGS -u CXX`; the pre-commit hook can abort without a message, so check `git log` after each commit, and if the hook rewrote a file, review the rewrite, stage it and commit again.
- Every new source file opens with `// Copyright 2026 Association of Universities for Research in Astronomy (AURA)` and `// SPDX-License-Identifier: LGPL-3.0-or-later`.
- Markdown: one sentence per line, American spelling. Comments describe the code as it is, never its history.
- A user-visible change to the npm package gets its `js:` entry under `Unreleased` in `CHANGELOG.md` in the same commit; `CanvasGrf` is itself unreleased, so its existing entry is extended.
- The README's TypeScript blocks are type-checked by `tools/build_js.sh --typecheck`.
- Do not touch the untracked `linux-sphmap-report.txt`, `plot3d-c-bugs.md`, other plans' `.superpowers/` content, or the `reference/starlink-ast` submodule.
- The SVG and WebGL views behave as today apart from the status wording this plan changes; the 20 s time limit (`TIME_LIMIT_MS`) covers every Worker request the page waits on.

## Review Focus

1. A fractional `devicePixelRatio` (1.5, 2.25): the canvas's backing size is rounded device pixels, but its CSS size equals the SVG image's, so the views overlay when flicked.
2. Flicking away while a Canvas bitmap is being drawn, and back before it arrives: a bitmap is shown only if its key still names the grid and view shown.
3. An edit or a turn between a Canvas request and its reply: the stale reply is dropped, and a turn is drawn once the reply in flight arrives.
4. A 2-D example loaded while the WebGL view is chosen: the page shows SVG and disables WebGL; a Canvas choice carries across examples, 2-D or 3-D.
5. A browser that cannot draw on a canvas in a Worker is told so once and Canvas is disabled; a grid that fails to draw on the canvas leaves Canvas available.

---

### Task 1: `CanvasGrf` in graphics coordinates 0 to 1

**Files:**
- Modify: `js/src/canvas.ts`
- Test: `js/test/canvas.test.mjs`, `js/test/plot3d.test.mjs`
- Modify: `js/README.md` (the `CanvasGrf` paragraph and the scene paragraph of "A cube in 3-D"), `CHANGELOG.md` (the `js: CanvasGrf` entry)

**Interfaces:**
- Produces: `CanvasGrfOptions.unitSquare?: boolean`, documented as: whether graphics coordinates 0 to 1 span the canvas each way, with y up, as `SvgGrf`'s span its image; false unless given, when graphics coordinates are the canvas's pixels.
  Either way the up vector of a text is a direction on the canvas, taken unscaled, and `scales` answers `[1, 1]`, as `SvgGrf` reads and answers them; `Scene.project` hands its up vectors as directions in page pixels and requires that.

- [ ] **Step 1: Write the failing tests in `js/test/canvas.test.mjs`**

Each uses `new FakeContext2D(600, 400)`, whose `measureText` gives 7 pixels a character, ascent 10 and descent 3, and `new CanvasGrf(context, { unitSquare: true })`.

```js
test("with unitSquare, graphics coordinates 0 to 1 span the canvas", () => {
  // line([0, 1], [0, 1]): moveTo [[0, 400]], lineTo [[600, 0]].
  // mark([0.5], [0.25], 2): fillText [["+", 300, 300]].
  // fillPolygon([0, 1, 1], [0, 0, 1]): moveTo [[0, 400]], lineTo [[600, 400], [600, 0]].
});

test("with unitSquare, a text box is in graphics coordinates", () => {
  // textExtent("abc", 0.5, 0.5, "BL", 0, 1) deep-equals
  //   { x: [300 / 600, 321 / 600, 321 / 600, 300 / 600], y: [197 / 400, 197 / 400, 210 / 400, 210 / 400] };
  // text("abc", 0.5, 0.5, "BL", 0, 1) translates to [300, 200] and does not rotate.
});

test("with unitSquare, an up vector is a direction on the canvas", () => {
  // text("abc", 0.5, 0.5, "BL", 1, 1) rotates once, by Math.PI / 4, on a 600 by 400 canvas.
});

test("with unitSquare, the character height is in graphics coordinates", () => {
  // charHeight() is [13 / 600, 13 / 400]; scales() is [1, 1].
});

test("a Plot in graphics coordinates 0 to 1 draws across the canvas with unitSquare", () => {
  // The aitoff FrameSet, as aitoffPlot reads it, in a Plot with graphics box [0.1, 0.1, 0.9, 0.9],
  // BASEBOX and SETTINGS, drawn through unitSquare on a 600 by 400 context: every moveTo and lineTo
  // lies in [0, 600] by [0, 400], and the lineTo x coordinates span more than 300.
});
```

In `js/test/plot3d.test.mjs`, importing `CanvasGrf` and `FakeContext2D`:

```js
test("a scene projects across a canvas through CanvasGrf with unitSquare", () => {
  // cubeScene() projected from orbit.camera(center) through window onto a 600 by 450 FakeContext2D,
  // with { pageWidth: 600, pageHeight: 450, erase: false, screenAlignedText: true }:
  // every moveTo and lineTo lies in [0, 600] by [0, 450], the lineTo x coordinates span more than 300,
  // and fillText is called at least 10 times.
});
```

- [ ] **Step 2: Run them and watch them fail**

Run: `env -u CC -u CFLAGS -u LDFLAGS -u CXX tools/build_js.sh --test`
Expected: the new tests FAIL (coordinates in pixels, the projection inside one pixel) but for the up-vector test, which passes today and pins that `unitSquare` leaves the up vector alone; every other test passes.

- [ ] **Step 3: Implement `unitSquare` in `js/src/canvas.ts`**

Convert at the edges and keep the arithmetic in canvas pixels with y up: a private method maps graphics (x, y) to pixels (x times the canvas width and y times its height under `unitSquare`, unchanged otherwise), `#y` flips as now, and the up vector goes to `#layout` as given.
`textExtent` divides its pixel box by the width and height, `charHeight` returns the pixel height divided by the width (text with a vertical baseline) and by the height (horizontal), and `scales` is unchanged.
Read the canvas size at each call.
Extend the class's doc comment with the option's meaning.

- [ ] **Step 4: Update the README and the changelog**

In the `CanvasGrf` paragraph, one sentence on `unitSquare`; in "A cube in 3-D", name `SvgGrf`, or `CanvasGrf` made with `unitSquare`, as the backends a scene is projected through.
Extend the `js: CanvasGrf` entry in `CHANGELOG.md`: with `unitSquare`, graphics coordinates 0 to 1 span the canvas, as a projected `Scene` draws them.

- [ ] **Step 5: Run the package's tests and type checks**

Run: `env -u CC -u CFLAGS -u LDFLAGS -u CXX tools/build_js.sh --test --typecheck`
Expected: every test passes, including the new ones; the type checks are clean.

- [ ] **Step 6: Commit**

```bash
git add js/src/canvas.ts js/test/canvas.test.mjs js/test/plot3d.test.mjs js/README.md CHANGELOG.md
git commit  # "Let CanvasGrf take graphics coordinates 0 to 1 over the canvas"
```

### Task 2: The Worker draws on a canvas

**Files:**
- Modify: `web/plotter/worker.js`, `web/plotter/webgl.js` (export the palette)
- Modify: `web/plotter/test/harness.mjs` (a `canvas` sender)
- Create: `web/plotter/test/canvas_view.test.mjs`
- Modify: `web/plotter/README.md` (the Worker's requests)

**Interfaces:**
- Consumes: `CanvasGrf` with `unitSquare` (Task 1).
- Produces, for Task 3:
  - Request `{ id, canvas: [width, height, ratio, azimuth, elevation, zoom, perspective] }`: `width` and `height` the Width and Height fields as numbers, in CSS pixels; `ratio` the page's `devicePixelRatio`; the last four `view.current` for a 3-D grid, ignored for a 2-D one.
  - Reply `{ id, bitmap, width, height }`, `bitmap` transferred, of `Math.round(width * ratio)` by `Math.round(height * ratio)` device pixels, `width` and `height` the CSS pixels it fills: the letterboxed box for a 3-D grid, as `projectSvg` sizes its SVG, and the Width and Height for a 2-D one.
  - Reply `{ id, error, unsupported: true }` when the Worker has no `OffscreenCanvas`, or its `OffscreenCanvas` no 2-D context; `{ id, error }` for any other failure; `{ id, internal }` as for the other requests.
- `webgl.js` exports its `CMAP0` list as `PLPLOT_COLOURS`.
- The harness's `startWorker` gains `canvas: (...args) => send({ canvas: args })`.

- [ ] **Step 1: Write the failing tests in `web/plotter/test/canvas_view.test.mjs`**

Use `startWorker({ OffscreenCanvas: FakeOffscreenCanvas })`, where `FakeOffscreenCanvas(width, height)` holds a `FakeContext2D` from `js/test/fake_context.mjs` whose `canvas` is the fake itself, `getContext("2d")` returns it and any other kind `null`, and `transferToImageBitmap()` returns `{ width, height, calls }` with the context's calls.

```js
test("the Worker draws a 2-D grid on a canvas where the SVG draws it", async () => {
  // plot(AITOFF's header and settings, "", 600, 600, " ", true), then canvas(600, 600, 2, NaN, NaN, 1, false):
  // reply width and height 600; bitmap 1200 by 1200; its first calls set fillStyle "#000000" and fillRect(0, 0, 1200, 1200);
  // the first font set is "30px sans-serif" (characters 1/40 of 600, at ratio 2);
  // every moveTo and lineTo lies in [120, 1080] each way (the square inside four character heights, at ratio 2);
  // fillText is called.
});

test("the Worker projects a 3-D grid onto a canvas from the view asked for", async () => {
  // plot(CUBE), then canvas(600, 600, 2, 30, 20, 1, true): reply width and height at most 600 with one equal to 600;
  // bitmap Math.round(width * 2) by Math.round(height * 2); every moveTo and lineTo inside the bitmap;
  // canvas(600, 600, 2, 60, 20, 1, true) draws different lineTo calls.
});

test("a fractional pixel ratio rounds the canvas, not the box", async () => {
  // plot(AITOFF), canvas(601, 600, 1.5, ...): reply 601 by 600, bitmap 902 by 900.
});

test("a Worker with no OffscreenCanvas cannot draw on a canvas", async () => {
  // startWorker() without the fake, plot(AITOFF), canvas(...): error matches /OffscreenCanvas/, unsupported is true.
});

test("a canvas before any grid is an error the browser is not blamed for", async () => {
  // canvas(...) on a new Worker: an error, unsupported undefined.
});

test("a 2-D grid has no 3-D scene to project", async () => {
  // plot(AITOFF), then project(...) and webgl(): error "no 3-D scene has been plotted".
});
```

- [ ] **Step 2: Run them and watch them fail**

Run: `env -u CC -u CFLAGS -u LDFLAGS -u CXX tools/build_plotter.sh --reuse-package --test`
Expected: the new tests FAIL (no `canvas` request); the rest pass.

- [ ] **Step 3: Implement `canvasBitmap(width, height, ratio, azimuth, elevation, zoom, perspective)` in `web/plotter/worker.js`**

- `keep` keeps a 2-D grid too: `{ kind: "2d", frame, pbox, plotSettings, pageLook }`, the FrameSet as read, after the version is selected, owned by the kept grid rather than by `plot`; a 3-D grid's kept object gains `kind: "3d"`, and `project` and `geometry` give "no 3-D scene has been plotted" for any other.
- `checkSize(width, height)` as the SVG path checks; no grid kept is a `Failure`; no `OffscreenCanvas`, or no 2-D context from one, is a `Failure` the reply marks `unsupported`, worded as the WebGL measure's are ("this browser cannot draw on a canvas in a Worker: …").
- Fill the canvas black before drawing; `CanvasGrf` options `colours: PLPLOT_COLOURS`, `background: "#000000"`, `lineWidth: ratio`.
- 2-D with `pageLook`: the square `SvgGrf`'s `equalAspect` gives an SVG of `width` by `height` (`Square::new` in `crates/starlink-ast/src/grf/svg.rs`: character height the shorter side over 40, margin four of those, side the smaller of width and height less two margins, centered), in CSS pixels, then times `ratio`; a new `Plot(frame, box, pbox)` with `plotSettings`, whose `box` is `graphicsBox(pbox)` mapped onto that square in device pixels with y up; `fontSize` the square's character height times `ratio`.
  Without `pageLook`: `unitSquare`, `graphicsBox(pbox)` unchanged, `fontSize` 14 times `ratio`.
- 3-D: the orbit and zoom as `project` and `projectSvg` make them, the box `letterbox(window, width, height)`, `unitSquare`, `fontSize` 14 times `ratio`, projected with `{ pageWidth, pageHeight }` the canvas's device size, `erase: false` and `screenAlignedText: true`.
- Dispatch the `canvas` request in `self.onmessage`, transferring the bitmap.

- [ ] **Step 4: Run the page's tests**

Run: `env -u CC -u CFLAGS -u LDFLAGS -u CXX tools/build_plotter.sh --reuse-package --test`
Expected: every test passes.

- [ ] **Step 5: Document the request in `web/plotter/README.md` and commit**

```bash
git add web/plotter/worker.js web/plotter/webgl.js web/plotter/test/harness.mjs web/plotter/test/canvas_view.test.mjs web/plotter/README.md
git commit  # "Draw the plotter's grid on a canvas in its Worker"
```

### Task 3: The page's three-way switch and Canvas view

**Files:**
- Modify: `web/plotter/index.html`, `web/plotter/plotter.js`, `web/plotter/plotter.css`
- Test: `web/plotter/test/page.test.mjs`
- Modify: `web/plotter/README.md`

**Interfaces:**
- Consumes: the `canvas` request and replies (Task 2).
- The switch is `<span id="views" class="view-switch" role="radiogroup" aria-label="Drawn with" hidden>` with radios `view-svg`, `view-canvas` and `view-webgl`, in the Grid panel before `#camera`, shown for every grid drawn; `view-webgl` is disabled for a 2-D grid.
- Status lines: "Drawn with SVG in N ms.", "Drawn with Canvas in N ms.", "Drawn with WebGL in N ms.", "Drawing with Canvas…", "Drawing with WebGL…", "Canvas is not available: <error>.", "The grid could not be drawn with Canvas: <error>", and "Stopped: drawing with Canvas took longer than 20 s. Pick Canvas again after the next edit to retry."
  N counts from the edit for the first view drawn after it, and from the switch or turn otherwise; a view shown from what was kept repeats the time it was drawn in.

- [ ] **Step 1: Extend the harness and write the failing tests in `web/plotter/test/page.test.mjs`**

`FakeElement` gains `disabled` and a `getContext(kind)` returning one object per element with `transferFromImageBitmap(bitmap)` recording the bitmap; `IDS` gains `views` and `view-canvas`; `loadPage` takes `{ ratio }` for `devicePixelRatio`, 2 by default; `kinds` names `canvas` requests.

```js
test("a 2-D grid shows the switch with WebGL disabled", async () => {});
test("Canvas draws a 2-D grid once, and flicking asks nothing more", async () => {
  // canvas request [600, 600, 2, ...]; grid's child a CANVAS holding the reply's bitmap, style.width "600px";
  // status /^Drawn with Canvas in \d+ ms\.$/; SVG then Canvas again: the IMG, then the same canvas, no new request.
});
test("an edit in the Canvas view keeps the canvas until the new bitmap", async () => {});
test("turning a 3-D grid in the Canvas view asks for one bitmap at a time", async () => {});
test("the three views of a 3-D grid share the camera", async () => {
  // Turned in Canvas, WebGL's setOrbit gets the turned orbit; SVG asks project with the turned angles.
});
test("flicking away while Canvas draws drops its bitmap", async () => {});
test("a browser without a canvas in Workers disables Canvas", async () => {
  // reply { error, unsupported: true }: view-canvas disabled, SVG chosen and shown, status "Canvas is not available: …".
});
test("a drawing error with Canvas leaves Canvas available", async () => {});
test("drawing with Canvas stops at the time limit", async () => {
  // expire(): the Worker is terminated, view-svg is checked and the SVG shown, status names Canvas and 20 s.
});
test("an edit while drawing with Canvas stops the Worker", async () => {});
test("a 2-D grid chosen in WebGL is shown in SVG", async () => {});
test("the canvas has the SVG's size at any pixel ratio", async () => {
  // ratio 1.5: the request carries 1.5, and style.width is the reply's width in CSS pixels.
});
```

Update the existing tests for the new status wording and the switch's place.

- [ ] **Step 2: Run them and watch them fail**

Run: `env -u CC -u CFLAGS -u LDFLAGS -u CXX tools/build_plotter.sh --reuse-package --test`
Expected: the new tests FAIL; the updated existing ones fail only on wording until Step 3.

- [ ] **Step 3: Implement the switch and the Canvas view**

- `index.html` and `plotter.css`: the switch as above; `#camera` keeps Reset view, Perspective and the hint.
- `plotter.js`: `mode` is `'svg'`, `'canvas'` or `'webgl'`; a kept view per backend, each with the key it was drawn for (the draw's id for a 2-D grid, the draw's id and `view.current` for a 3-D one) and its time; a `canvasInFlight` request with its key and time limit, coalesced as `project` coalesces; `setMode` shows a kept view whose key matches without a request; `redraw` stops the Worker while a canvas request is in flight; `endView` and `dropView` clear the canvas state; a reply is shown only if its key matches the grid and view shown.
- Update the file's header comment for the three views.

- [ ] **Step 4: Run the page's tests**

Run: `env -u CC -u CFLAGS -u LDFLAGS -u CXX tools/build_plotter.sh --reuse-package --test`
Expected: every test passes.

- [ ] **Step 5: Look at it in a browser**

Build with `tools/build_plotter.sh --reuse-package`, open `target/plotter/fits-plotter.html` in headless Chrome, and screenshot AITOFF in SVG and Canvas and CUBE in all three views at the same turned orbit.
Expected: each pair overlays to within a pixel or two in line positions, text in the canvas's own font, and the status names each backend.

- [ ] **Step 6: Document the views in `web/plotter/README.md` and commit**

```bash
git add web/plotter/index.html web/plotter/plotter.js web/plotter/plotter.css web/plotter/test/page.test.mjs web/plotter/README.md
git commit  # "Flick the plotter's grid between SVG, Canvas and WebGL"
```

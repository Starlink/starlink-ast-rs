// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The drawing Worker of the browser FITS plotter, written against the
// starlink-ast package as any consumer's code is. tools/build_plotter.sh
// bundles it with the package into one classic script, which the page runs in
// a Worker made from its text; web/plotter/test/harness.mjs runs that script
// in Node.
//
// It follows the steps of fplottest.f, the program behind the AST FITS
// plotter page the C library's authors host: it reads a FITS header through
// a FitsChan, writes the coordinate system back out as FITS-WCS cards and as
// Native text, and draws an annotated grid of it as SVG.
// tools/oracle_fixtures/fits_plotter_probe.c runs the same steps on the C
// library, and web/plotter/test/compare.test.mjs compares the two.
//
// A header whose selected coordinate system has three axes is drawn as a
// Plot3D instead: its grid is recorded once in a Scene, which a `project`
// request draws again from any viewpoint. A `webgl` request draws the
// Plot3D once more through CollectingGrf3D, for the page's WebGL view.
// A `canvas` request draws the last grid, of either kind, through the
// package's CanvasGrf on an OffscreenCanvas, for the page's Canvas view.
//
// The first message carries the compiled module to instantiate, each later
// one a request, and each request gets one reply. A request with `args`
// plots a header; one with `project` draws the last 3-D plot's grid again;
// one with `webgl` sends the geometry of that grid; one with `canvas` sends
// a bitmap of the last grid.
// An error the library reports, or the page's own checks make, is the
// output's error, in their words. Anything else thrown is a bug: the reply
// reports an internal error, and the page replaces the Worker.

import {
  AstError,
  CanvasGrf,
  FitsChan,
  Frame,
  FrameSet,
  Orbit,
  Plot,
  Plot3D,
  Scene,
  SvgGrf,
  initSync,
  legibleScale,
  toNative,
} from "starlink-ast";

import { PLPLOT_COLOURS, fontContext, measureEms } from "./webgl.js";
import { CollectingGrf3D } from "./webgl_grf3d.js";

/** The smallest image side drawn, in pixels. */
const MIN_SIZE = 16;
/** The largest image side drawn, in pixels. */
const MAX_SIZE = 4096;

// fplottest.f computes its graphics box in single precision, and the 3-D
// view's window and zoom are single precision too: every such step is
// rounded with Math.fround.
const f = Math.fround;

/** The smallest window scale factor a projection draws with. */
const MIN_ZOOM = f(0.2);
/** The largest window scale factor a projection draws with. */
const MAX_ZOOM = 10;

/** An output's error that the page's own checks report. */
class Failure extends Error {}

/** A Failure because this browser lacks something a view needs. */
class Unsupported extends Failure {}

/**
 * The output of `e`: `{ error }` with the messages of the library's error or
 * of a Failure, one per line, and `unsupported` for an Unsupported; null for
 * anything else, which is a bug.
 */
function failed(e) {
  if (e instanceof Unsupported) {
    return { error: e.message, unsupported: true };
  }
  if (e instanceof AstError || e instanceof Failure) {
    return { error: e.message };
  }
  return null;
}

/** `make()` as an output: `{ text }`, or what `failed` makes of its error. */
function attempt(make) {
  try {
    return { text: make() };
  } catch (e) {
    const out = failed(e);
    if (out === null) {
      throw e;
    }
    return out;
  }
}

/**
 * The objects made while `run(own)` runs, each passed through `own`, freed
 * once it returns or throws.
 */
function owning(run) {
  const owned = [];
  try {
    return run((object) => {
      owned.push(object);
      return object;
    });
  } finally {
    for (const object of owned) {
      object.free();
    }
  }
}

/** The lines of `text`, each without its line ending. */
function lines(text) {
  const all = text.split("\n").map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
  if (all.at(-1) === "") {
    all.pop();
  }
  return all;
}

/**
 * NAXISn, the keyword's value as an integer read from the first card, or
 * 100 if the keyword is absent; a value that is not an integer is the
 * library's error.
 */
function naxis(fc, key) {
  fc.clear("Card");
  return fc.getFitsI(key) ?? 100;
}

/** The header read: the object read, or null, and the NAXIS1 to NAXIS3 values. */
function readHeader(fc, header) {
  for (const line of lines(header)) {
    fc.putFits(line, false);
  }
  const dims = [naxis(fc, "NAXIS1"), naxis(fc, "NAXIS2"), naxis(fc, "NAXIS3")];
  fc.clear("Card");
  return { object: fc.read(), dims };
}

/**
 * The FITS-WCS cards: written at the start of the FitsChan, which is rewound
 * rather than emptied, then every card listed.
 */
function fitsText(fc, object) {
  fc.clear("Card");
  fc.setAttr("Encoding", "FITS-WCS");
  if (fc.write(object) === 0) {
    throw new Failure("Failed to create new FITS headers");
  }
  fc.clear("Card");
  let text = "";
  for (let card = fc.findFits("%f", true); card !== null; card = fc.findFits("%f", true)) {
    text += `${card}\n`;
  }
  return text;
}

/** The object as Native text. */
function astText(object) {
  const text = toNative(object);
  if (text === "") {
    throw new Failure("Failed to write FrameSet to standard output");
  }
  return text;
}

/** Makes current the Frame the version character names. */
function selectVersion(object, version) {
  if (version === " ") {
    return;
  }
  const notFound = new Failure(
    "The supplied FITS headers do not define a coordinate system with the " +
      `requested version character '${version}'.`,
  );
  // A FitsChan read gives a FrameSet; anything else has no other axes.
  if (!(object instanceof FrameSet)) {
    throw notFound;
  }
  if (version === "$") {
    object.current = "base";
    return;
  }
  const index = object.findIdent(version);
  if (index === null) {
    throw notFound;
  }
  object.current = index;
}

/**
 * fplottest.f's graphics box: the unit square of its equal-aspect PGPLOT
 * window less 5% on each side, then narrowed on one axis to the plot box's
 * aspect ratio, all in single precision as the Fortran is.
 */
function graphicsBox(pbox) {
  const g = [0, 0, 1, 1];
  const margin = f(0.05);
  let range = f(g[2] - g[0]);
  g[0] = f(g[0] + f(margin * range));
  g[2] = f(g[2] - f(margin * range));
  range = f(g[3] - g[1]);
  g[1] = f(g[1] + f(margin * range));
  g[3] = f(g[3] - f(margin * range));
  let asp = Math.abs(f(f(pbox[3] - pbox[1]) / f(pbox[2] - pbox[0])));
  // Written as the Fortran tests it, so that a NaN ratio (a plot box with no
  // area) stays NaN and the Plot reports the box.
  if (asp < f(0.2) || asp > 5) {
    asp = 1;
  }
  if (asp > 1) {
    const delta = f(f(f(asp - 1) * f(g[2] - g[0])) / f(2 * asp));
    g[2] = f(g[2] - delta);
    g[0] = f(g[0] + delta);
  } else {
    const delta = f(f(f(1 - asp) * f(g[3] - g[1])) / 2);
    g[3] = f(g[3] - delta);
    g[1] = f(g[1] + delta);
  }
  return g;
}

/** Why `value` is not an image side in pixels, or null when it is one. */
function pixelsError(name, value) {
  const range = `must be a whole number of pixels from ${MIN_SIZE} to ${MAX_SIZE}`;
  if (Number.isNaN(value)) {
    return `The image ${name} is not a number; it ${range}.`;
  }
  if (!Number.isInteger(value) || value < MIN_SIZE || value > MAX_SIZE) {
    return `The image ${name} ${range}, not ${value}.`;
  }
  return null;
}

/** Checks the image size, a Failure naming `width` or `height` when either is not one. */
function checkSize(width, height) {
  const errors = [pixelsError("width", width), pixelsError("height", height)].filter((e) => e !== null);
  if (errors.length > 0) {
    throw new Failure(errors.join("\n"));
  }
}

/** The annotated grid as SVG. */
function svgText(frame, pbox, plotSettings, width, height, pageLook) {
  checkSize(width, height);
  return owning((own) => {
    const svg = own(new SvgGrf({ width, height, equalAspect: pageLook, unicode: pageLook, subpixel: pageLook }));
    const plot = own(new Plot(frame, graphicsBox(pbox), pbox));
    plot.set(plotSettings);
    plot.grid(svg);
    return svg.finish();
  });
}

/**
 * The size of the largest box of the aspect ratio of `window` that fits in
 * `width` by `height` pixels, in whole pixels and at least one pixel on each
 * side.
 */
function letterbox(window, width, height) {
  const aspect = Math.abs(f(f(window.x2 - window.x1) / f(window.y2 - window.y1)));
  const [w, h] = width > aspect * height ? [Math.round(aspect * height), height] : [width, Math.round(width / aspect)];
  return [Math.min(width, Math.max(1, w)), Math.min(height, Math.max(1, h))];
}

/**
 * The recorded grid seen from `orbit` about the cube's center, through the
 * automatic window scaled by `zoom` (above one shows more, below one less),
 * as an SVG document.
 *
 * `zoom` is clamped to MIN_ZOOM to MAX_ZOOM, and a value that is not finite
 * counts as 1. The document is the largest box of the window's aspect ratio
 * that fits in `width` by `height` pixels, so the view is not stretched;
 * `pageLook` draws minus signs as U+2212 and places points to a hundredth of
 * a pixel, as the page shows them. Text is drawn screen-aligned, at the size
 * it would have facing the camera at its depth, over a box cleared on the
 * page, so labels stay readable however the view is turned.
 */
function projectSvg(kept, orbit, zoom, width, height, pageLook) {
  checkSize(width, height);
  return owning((own) => {
    const { camera, window } = viewOf(own, kept, orbit, zoom);
    const [boxWidth, boxHeight] = letterbox(window, width, height);
    const svg = own(
      new SvgGrf({
        width: boxWidth,
        height: boxHeight,
        eraseUnderText: true,
        equalAspect: false,
        unicode: pageLook,
        subpixel: pageLook,
      }),
    );
    kept.scene.project(camera, window, svg, {
      pageWidth: boxWidth,
      pageHeight: boxHeight,
      erase: false,
      screenAlignedText: true,
    });
    return svg.finish();
  });
}

/**
 * The orbit of a kept 3-D grid from `azimuth`, `elevation` and
 * `perspective`, as `project` takes them, passed through `own`.
 */
function orbitOf(own, kept, azimuth, elevation, perspective) {
  return own(own(own(kept.auto.withAzimuth(azimuth)).withElevation(elevation)).withPerspective(Boolean(perspective)));
}

/**
 * The camera and window a kept 3-D grid is projected with from `orbit` at
 * window scale `zoom`, clamped to MIN_ZOOM to MAX_ZOOM, a value that is not
 * finite counting as 1; each passed through `own`.
 */
function viewOf(own, kept, orbit, zoom) {
  let z = f(zoom);
  z = Number.isFinite(z) ? Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z)) : 1;
  return { camera: own(orbit.camera(kept.center)), window: own(kept.window.scaled(z)) };
}

/** Frees the objects of a kept grid. */
function freeKept(kept) {
  for (const object of [kept.frame, kept.plot, kept.scene, kept.window, kept.auto]) {
    object?.free();
  }
}

/**
 * The grid of a 3-D coordinate system: a Plot3D over the unit cube with the
 * plot box of the pixels, its grid recorded at the legible scale of the
 * cube's automatic window, and the cube's automatic camera. The Plot3D is
 * kept to draw for WebGL. The caller frees it.
 */
function record3d(frame, dims, plotSettings) {
  const [n1, n2, n3] = dims.map((n) => n + 0.5);
  const pbox = [0.5, 0.5, 0.5, n1, n2, n3];
  const lbnd = [0, 0, 0];
  const ubnd = [1, 1, 1];
  const kept = { kind: "3d", plot: new Plot3D(frame, [...lbnd, ...ubnd], pbox) };
  try {
    kept.plot.set(plotSettings);
    const { orbit, window, center } = Orbit.auto(lbnd, ubnd);
    Object.assign(kept, { window, center, auto: orbit });
    kept.scene = new Scene(legibleScale(window));
    kept.plot.grid(kept.scene);
    return kept;
  } catch (e) {
    freeKept(kept);
    throw e;
  }
}

/**
 * The last grid plotted, which `canvas` draws again, or null: a 2-D grid,
 * `{ kind: "2d", frame, pbox, plotSettings, pageLook }`, or a 3-D one as
 * `record3d` keeps it, which `project` and `geometry` draw too.
 */
let last = null;

/** Makes `kept` the last grid, freeing the one it replaces. */
function keep(kept) {
  if (last !== null) {
    freeKept(last);
  }
  last = kept;
}

/** A Frame of the package, of whichever class. */
function isFrame(object) {
  return object instanceof Frame || object instanceof FrameSet || object instanceof Plot || object instanceof Plot3D;
}

/**
 * Reads the header and makes the three outputs, as fplottest.f does: each
 * `{ text }` or `{ error }`, with `kept` the grid drawn, to keep, or null
 * when none was.
 *
 * A failure to read the header, or a header with no coordinate system,
 * fails every output; otherwise each output fails or succeeds on its own.
 * When the coordinate system to plot has three axes, its grid is a Plot3D in
 * the unit cube, and `svg` is its drawing from the automatic camera.
 */
function plot(header, plotSettings, fitschanSettings, width, height, version, pageLook) {
  return owning((own) => {
    let read;
    try {
      const fc = own(new FitsChan(fitschanSettings));
      read = { fc, ...readHeader(fc, header) };
    } catch (e) {
      if (!(e instanceof AstError)) {
        throw e;
      }
      return { svg: { error: e.message }, fits: { error: e.message }, ast: { error: e.message }, kept: null };
    }
    const { fc, object, dims } = read;
    if (object === null) {
      const error = "!!! No object read from file!!!";
      return { svg: { error }, fits: { error }, ast: { error }, kept: null };
    }
    let kept = null;
    try {
      const fits = attempt(() => fitsText(fc, object));
      const ast = attempt(() => astText(object));
      const svg = attempt(() => {
        selectVersion(object, version);
        // The message C's Plot constructor gives for an object that is not a
        // Frame, as its pointer check (astMAKE_CHECK) words it.
        if (!isFrame(object)) {
          throw new Failure(`Pointer to Frame required, but pointer to ${object.get("Class")} given.`);
        }
        if (object.naxes === 3) {
          const recorded = record3d(object, dims, plotSettings);
          try {
            const text = projectSvg(recorded, recorded.auto, 1, width, height, pageLook);
            kept = recorded;
            return text;
          } finally {
            if (kept === null) {
              freeKept(recorded);
            }
          }
        }
        const pbox = [0.5, 0.5, dims[0] + 0.5, dims[1] + 0.5];
        const text = svgText(object, pbox, plotSettings, width, height, pageLook);
        kept = { kind: "2d", frame: object, pbox, plotSettings, pageLook };
        return text;
      });
      return { svg, fits, ast, kept };
    } finally {
      // A 2-D grid keeps the object read.
      if (kept?.frame !== object) {
        object.free();
      }
    }
  });
}

/**
 * The last 3-D plot's grid seen from the orbit at `azimuth` and `elevation`,
 * in degrees, at the automatic orbit's distance, through the automatic
 * window scaled by `zoom`, perspective or orthographic, as an SVG document of
 * at most `width` by `height` pixels: `{ text }` or `{ error }`.
 *
 * The elevation is clamped to -89 to 89 and `zoom` to MIN_ZOOM to MAX_ZOOM;
 * an angle that is not finite keeps the automatic orbit's, and a zoom that is
 * not finite counts as 1.
 */
function project(azimuth, elevation, zoom, perspective, width, height, pageLook) {
  if (last?.kind !== "3d") {
    return { error: "no 3-D scene has been plotted" };
  }
  return owning((own) => {
    const orbit = orbitOf(own, last, azimuth, elevation, perspective);
    return attempt(() => projectSvg(last, orbit, zoom, width, height, pageLook));
  });
}

// The height in mm of a character at a text size of 1, as SceneGrf3d records
// text, on a page of the scene's scale in mm per world unit.
const CHARACTER_MM = 4;

/**
 * The last 3-D plot's grid drawn through CollectingGrf3D, with text measured
 * in the WebGL view's font on an OffscreenCanvas, as high as the recorded
 * scene's, so that labels are laid out as in the SVG view; and what the view
 * looks at it with, as the SVG view's camera does: the automatic window
 * `[x1, x2, y1, y2]`, the cube's center and the automatic orbit's distance.
 * `{ text }` or `{ error }`, the text being the geometry.
 */
function geometry() {
  if (last?.kind !== "3d") {
    return { error: "no 3-D scene has been plotted" };
  }
  return attempt(() => {
    // A browser that cannot measure text in a Worker cannot lay out the
    // view's text: its error, not an internal one.
    if (typeof OffscreenCanvas === "undefined") {
      throw new Unsupported("this browser cannot measure text in a Worker: it has no OffscreenCanvas");
    }
    const canvas = new OffscreenCanvas(1, 1);
    if (canvas.getContext("2d") === null) {
      throw new Unsupported("this browser cannot measure text in a Worker: its OffscreenCanvas has no 2-D context");
    }
    const context = fontContext(canvas);
    const measure = (text, size) => {
      const m = measureEms(context, text);
      return { width: m.width * size, ascent: m.ascent * size, descent: m.descent * size };
    };
    const grf = new CollectingGrf3D(measure, CHARACTER_MM, legibleScale(last.window));
    last.plot.grid(grf);
    const w = last.window;
    return { ...grf.result(), window: [w.x1, w.x2, w.y1, w.y2], center: last.center, distance: last.auto.distance };
  });
}

/** An error that says this browser cannot draw on a canvas in a Worker. */
/**
 * The square graphics coordinates 0 to 1 span on an SVG image of `width` by
 * `height` pixels that SvgGrf draws with `equalAspect`, as PGPLOT lays out a
 * page: the largest square, centered, inside a margin of four character
 * heights, a character being 1/40 of the image's shorter side; in single
 * precision, as SvgGrf computes it.
 */
function equalAspectSquare(width, height) {
  const charHeight = f(Math.min(width, height) / 40);
  const margin = f(4 * charHeight);
  const side = Math.min(f(width - f(2 * margin)), f(height - f(2 * margin)));
  return { x0: f(f(width - side) / 2), y0: f(f(height - side) / 2), side, charHeight };
}

/**
 * `text()` and `textExtent()` of CanvasGrf, whose RangeError for a text
 * with no up direction is a Failure: a view seen edge-on to a text's face
 * gives it one, which SvgGrf reports as the library's error.
 */
function drawingText(draw) {
  try {
    return draw();
  } catch (e) {
    throw e instanceof RangeError ? new Failure(e.message) : e;
  }
}

/**
 * `grf`, a CanvasGrf, with each text drawn over its box filled with the
 * background, as the SVG view's SvgGrf draws text, so that lines drawn
 * earlier stop short of it, and a text with no up direction a Failure.
 */
class ErasingGrf {
  #grf;

  constructor(grf) {
    this.#grf = grf;
  }

  line(x, y) {
    this.#grf.line(x, y);
  }

  mark(x, y, type) {
    this.#grf.mark(x, y, type);
  }

  text(text, x, y, just, upx, upy) {
    drawingText(() => {
      if (text !== "") {
        const box = this.#grf.textExtent(text, x, y, just, upx, upy);
        this.#grf.fillPolygon(box.x, box.y);
      }
      this.#grf.text(text, x, y, just, upx, upy);
    });
  }

  textExtent(text, x, y, just, upx, upy) {
    return drawingText(() => this.#grf.textExtent(text, x, y, just, upx, upy));
  }

  charHeight() {
    return this.#grf.charHeight();
  }

  scales() {
    return this.#grf.scales();
  }

  attr(attr, value, prim) {
    return this.#grf.attr(attr, value, prim);
  }

  cap(cap, value) {
    return this.#grf.cap(cap, value);
  }

  fillPolygon(x, y) {
    this.#grf.fillPolygon(x, y);
  }
}

/**
 * The last grid drawn through CanvasGrf on an OffscreenCanvas, in PLplot's
 * colours on black as the SVG view draws it, for a page whose
 * `devicePixelRatio` is `ratio`: `{ bitmap, width, height }`, an ImageBitmap
 * of the `width` by `height` pixels it fills on the page, or `{ error }`,
 * with `unsupported` when this browser cannot draw on a canvas in a Worker.
 *
 * A 2-D grid fills the Width by Height asked for; with the page's look it is
 * drawn in pixels with the graphics box and character height the SVG view's
 * equal-aspect layout gives it, so that the two views overlay. A 3-D grid is
 * projected from the view `project` takes, onto the box `projectSvg` draws
 * it in. The canvas is the box in device pixels, so that lines and text are
 * sharp, at most MAX_SIZE on a side.
 */
function canvasBitmap(width, height, ratio, azimuth, elevation, zoom, perspective) {
  if (last === null) {
    return { error: "no grid has been plotted" };
  }
  const kept = last;
  try {
    checkSize(width, height);
    if (typeof OffscreenCanvas === "undefined") {
      throw new Unsupported("this browser cannot draw on a canvas in a Worker: it has no OffscreenCanvas");
    }
    return owning((own) => {
      let draw;
      let box = [width, height];
      if (kept.kind === "3d") {
        const orbit = orbitOf(own, kept, azimuth, elevation, perspective);
        const { camera, window } = viewOf(own, kept, orbit, zoom);
        box = letterbox(window, width, height);
        draw = (grf, pageWidth, pageHeight) =>
          kept.scene.project(camera, window, grf, { pageWidth, pageHeight, erase: false, screenAlignedText: true });
      }
      const r = Math.min(Number.isFinite(ratio) && ratio > 0 ? ratio : 1, MAX_SIZE / Math.max(...box));
      const canvas = new OffscreenCanvas(Math.max(1, Math.round(box[0] * r)), Math.max(1, Math.round(box[1] * r)));
      const context = canvas.getContext("2d");
      if (context === null) {
        throw new Unsupported(
          "this browser cannot draw on a canvas in a Worker: its OffscreenCanvas has no 2-D context",
        );
      }
      context.fillStyle = PLPLOT_COLOURS[0];
      context.fillRect(0, 0, canvas.width, canvas.height);
      const options = { colours: PLPLOT_COLOURS, background: PLPLOT_COLOURS[0], lineWidth: r };
      if (kept.kind === "3d") {
        const grf = new ErasingGrf(new CanvasGrf(context, { ...options, unitSquare: true, fontSize: 14 * r }));
        draw(grf, canvas.width, canvas.height);
      } else {
        let graphbox = graphicsBox(kept.pbox);
        let fontSize = 14 * r;
        if (kept.pageLook) {
          // The pixels, y up, of the SVG view's graphics coordinates.
          const sq = equalAspectSquare(width, height);
          const [gx1, gy1, gx2, gy2] = graphbox;
          const x = (g) => (sq.x0 + g * sq.side) * r;
          const y = (g) => (height - sq.y0 - sq.side + g * sq.side) * r;
          graphbox = [x(gx1), y(gy1), x(gx2), y(gy2)];
          fontSize = sq.charHeight * r;
        }
        const grf = new ErasingGrf(new CanvasGrf(context, { ...options, unitSquare: !kept.pageLook, fontSize }));
        const plot = own(new Plot(kept.frame, graphbox, kept.pbox));
        plot.set(kept.plotSettings);
        plot.grid(grf);
      }
      return { bitmap: canvas.transferToImageBitmap(), width: box[0], height: box[1] };
    });
  } catch (e) {
    const out = failed(e);
    if (out === null) {
      throw e;
    }
    return out;
  }
}

/** The buffers of `geometry`'s arrays, to transfer rather than copy. */
function transferables(geometry) {
  return [geometry.lines, geometry.lineColours, ...Object.values(geometry.marks)].map((a) => a.buffer);
}

self.onmessage = (event) => {
  const message = event.data;
  if (message.module !== undefined) {
    initSync(message.module);
    return;
  }
  let reply;
  let transfer = [];
  try {
    if (message.project !== undefined) {
      const out = project(...message.project);
      reply = { id: message.id, svg: out.text, error: out.error };
    } else if (message.canvas !== undefined) {
      reply = { id: message.id, ...canvasBitmap(...message.canvas) };
      if (reply.bitmap !== undefined) {
        transfer = [reply.bitmap];
      }
    } else if (message.webgl !== undefined) {
      const out = geometry();
      reply = { id: message.id, geometry: out.text, error: out.error, unsupported: out.unsupported };
      if (out.text !== undefined) {
        transfer = transferables(out.text);
      }
    } else {
      const [header, plotSettings, fitschanSettings, width, height, version, pageLook] = message.args;
      // The version character is the first character given, a space when
      // none is.
      const out = plot(
        header,
        plotSettings,
        fitschanSettings,
        width,
        height,
        [...version][0] ?? " ",
        pageLook,
      );
      keep(out.kept);
      const auto = out.kept?.auto;
      reply = {
        id: message.id,
        svg: out.svg.text,
        svgError: out.svg.error,
        fits: out.fits.text,
        fitsError: out.fits.error,
        ast: out.ast.text,
        astError: out.ast.error,
        is3d: out.kept?.kind === "3d",
        orbit: auto === undefined ? [] : [auto.azimuth, auto.elevation, 1, auto.perspective ? 1 : 0],
      };
    }
  } catch (e) {
    reply = { id: message.id, internal: String(e) };
    transfer = [];
  }
  self.postMessage(reply, transfer);
};

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// plotter.js, the page's script, run in a node:vm context with stand-ins for
// the elements of index.html, the Worker and the WebGL view.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

/** An element of the page, with what plotter.js uses of one. */
class FakeElement {
  constructor(tagName) {
    this.tagName = tagName.toUpperCase();
    this.value = "";
    this.textContent = "";
    this.hidden = false;
    this.checked = false;
    this.disabled = false;
    this.title = "";
    this.attributes = {};
    this.style = {};
    this.children = [];
    this.classes = new Set();
    this.listeners = new Map();
    this.classList = {
      add: (name) => this.classes.add(name),
      remove: (name) => this.classes.delete(name),
      toggle: (name, on) => (on ? this.classes.add(name) : this.classes.delete(name)),
    };
  }

  get firstElementChild() {
    return this.children[0] ?? null;
  }

  replaceChildren(...nodes) {
    this.children = nodes;
  }

  appendChild(node) {
    this.children.push(node);
    return node;
  }

  addEventListener(type, listener) {
    if (!this.listeners.has(type)) {
      this.listeners.set(type, []);
    }
    this.listeners.get(type).push(listener);
  }

  dispatch(type, event = {}) {
    for (const listener of this.listeners.get(type) ?? []) {
      listener(event);
    }
  }

  setPointerCapture() {}

  setAttribute(name, value) {
    this.attributes[name] = String(value);
  }

  /** A context of `kind`, made once: a bitmaprenderer's records each bitmap it is given. */
  getContext(kind) {
    this.context ??= { kind, bitmaps: [], transferFromImageBitmap: (bitmap) => this.context.bitmaps.push(bitmap) };
    return this.context.kind === kind ? this.context : null;
  }
}

const IDS = [
  "example", "header", "plot-settings", "fitschan-settings", "width", "height", "version",
  "status", "views", "view-svg", "view-canvas", "view-webgl", "view-canvas-label", "view-webgl-label", "camera",
  "reset-view", "perspective", "grid", "fits", "ast",
];

/** Resolves once `ready()` is true, checking after each turn of the event loop. */
async function until(ready) {
  for (let i = 0; i < 100; i++) {
    if (ready()) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  assert.fail("timed out");
}

const SVG = '<svg xmlns="http://www.w3.org/2000/svg"/>';

// The page's time limit.
const TIME_LIMIT_MS = 20000;

/** A Worker's reply to a plot of a 3-D header. */
const THREE_D = { svg: SVG, fits: "the cards", ast: "the FrameSet", is3d: true, orbit: [30, 20, 1, 1] };

/** A Worker's reply to a plot of a 2-D header. */
const TWO_D = { svg: SVG, fits: "the cards", ast: "the FrameSet", is3d: false, orbit: [] };

/** A Worker's reply to a canvas request: a bitmap of `width` by `height` pixels at a pixel ratio of 2. */
function bitmapOf(width = 600, height = 600) {
  return { bitmap: { width: 2 * width, height: 2 * height }, width, height };
}

/** The geometry of a 3-D grid, as the Worker sends it. */
function geometryOf(window) {
  return {
    lines: Float32Array.of(0, 0, 0, 1, 1, 1),
    lineColours: Float32Array.of(1, 1),
    marks: {
      positions: new Float32Array(0),
      norms: new Float32Array(0),
      types: new Int32Array(0),
      sizes: new Float32Array(0),
      colours: new Float32Array(0),
    },
    texts: [],
    window,
    center: [0.5, 0.5, 0.5],
    distance: 3,
  };
}

/** Each request as what it asks for. */
function kinds(requests) {
  return requests.map((r) =>
    r.args !== undefined ? "plot" : r.webgl !== undefined ? "webgl" : r.canvas !== undefined ? "canvas" : "project",
  );
}

/** Picks a view in the switch, as a click does. */
function choose(elements, mode) {
  elements[`view-${mode}`].checked = true;
  elements[`view-${mode}`].dispatch("change");
}

/**
 * plotter.js run with stand-ins: `reply(worker, message)` is a Worker's reply
 * to a request, or undefined for none. Each Worker and WebGL view the page
 * makes, every request it posts and every object URL it makes are kept.
 * `webglWorks` false makes every WebGL view fail as a browser without WebGL
 * does; `ratio` is the device's pixel ratio. The page's time limits run out
 * only when `expire()` is called.
 */
function loadPage(reply, { webglWorks = true, ratio = 2 } = {}) {
  const elements = Object.fromEntries(IDS.map((id) => [id, new FakeElement(id === "grid" ? "div" : "input")]));
  elements.width.value = "600";
  elements.height.value = "600";
  const workers = [];
  const requests = [];
  class FakeWorker {
    constructor(url) {
      this.url = url;
      this.terminated = false;
      workers.push(this);
    }

    postMessage(message) {
      if (message.module !== undefined) {
        return;
      }
      requests.push(message);
      const answer = reply(this, message);
      if (answer === undefined) {
        return;
      }
      setTimeout(() => {
        if (!this.terminated) {
          this.onmessage({ data: { id: message.id, ...answer } });
        }
      }, 0);
    }

    terminate() {
      this.terminated = true;
    }
  }
  const views = [];
  class FakeWebGLView {
    constructor(canvas) {
      if (!webglWorks) {
        throw new Error("no WebGL context");
      }
      this.canvas = canvas;
      this.geometry = null;
      this.orbits = [];
      this.disposed = false;
      views.push(this);
    }

    setGeometry(geometry) {
      this.geometry = geometry;
    }

    setOrbit(orbit) {
      this.orbits.push(orbit);
    }

    dispose() {
      this.disposed = true;
    }
  }
  const blobs = new Map();
  const limits = new Set();
  const expire = () => {
    const due = [...limits];
    limits.clear();
    for (const limit of due) {
      limit.run();
    }
  };
  const context = vm.createContext({
    document: {
      getElementById: (id) => elements[id],
      createElement: (tagName) => new FakeElement(tagName),
    },
    Worker: FakeWorker,
    PlotterWebGL: { WebGLView: FakeWebGLView },
    Blob,
    URL: {
      createObjectURL(blob) {
        const url = `blob:${blobs.size}`;
        blobs.set(url, blob);
        return url;
      },
      revokeObjectURL() {},
    },
    WebAssembly,
    atob,
    performance,
    setTimeout(run, ms) {
      if (ms < TIME_LIMIT_MS) {
        return setTimeout(run, ms);
      }
      const limit = { run };
      limits.add(limit);
      return limit;
    },
    clearTimeout(handle) {
      if (!limits.delete(handle)) {
        clearTimeout(handle);
      }
    },
    devicePixelRatio: ratio,
    PLOTTER_EXAMPLES: [{ name: "ONE", settings: "", version: " ", header: "SIMPLE  =                    T\n" }],
    // The smallest module: the eight bytes of its header.
    PLOTTER_WASM: "AGFzbQEAAAA=",
    PLOTTER_WORKER: "the bundled Worker script",
  });
  vm.runInContext(readFileSync(new URL("../plotter.js", import.meta.url), "utf8"), context);
  return { elements, workers, requests, views, blobs, expire };
}

test("an internal reply replaces the Worker", async () => {
  // The first Worker replies to its first plot as a trapped instance does,
  // the others draw.
  const page = loadPage((worker, message) => {
    if (message.args === undefined) {
      return undefined;
    }
    return worker === page.workers[0]
      ? { internal: "RuntimeError: unreachable" }
      : { svg: SVG, fits: "the cards", ast: "the FrameSet", is3d: false, orbit: [] };
  });
  const { elements, workers, blobs } = page;

  // The page draws its first example as it loads.
  await until(() => elements.grid.classes.has("error"));
  assert.equal(workers.length, 1);
  assert.equal(workers[0].terminated, true);
  assert.match(elements.grid.textContent, /^Internal error: .*\nRuntimeError: unreachable$/);
  assert.equal(await blobs.get(workers[0].url).text(), "the bundled Worker script");

  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => elements.fits.textContent === "the cards");
  assert.equal(workers.length, 2);
  assert.equal(workers[1].terminated, false);
  assert.equal(elements.grid.classes.has("error"), false);
  const img = elements.grid.firstElementChild;
  assert.equal(img.tagName, "IMG");
  assert.equal(await blobs.get(img.src).text(), SVG);
  assert.equal(elements.ast.textContent, "the FrameSet");
});

test("the WebGL switch asks for geometry once", async () => {
  // A 3-D grid, its geometry, and an SVG for each projection.
  const geometry = {
    lines: Float32Array.of(0, 0, 0, 1, 1, 1),
    lineColours: Float32Array.of(1, 1),
    marks: {
      positions: new Float32Array(0),
      norms: new Float32Array(0),
      types: new Int32Array(0),
      sizes: new Float32Array(0),
      colours: new Float32Array(0),
    },
    texts: [],
    window: [-1, 1, -2, 2],
    center: [0.5, 0.5, 0.5],
    distance: 3,
  };
  const { elements, requests, views } = loadPage((worker, message) => {
    if (message.args !== undefined) {
      return { svg: SVG, fits: "the cards", ast: "the FrameSet", is3d: true, orbit: [30, 20, 1, 1] };
    }
    if (message.webgl !== undefined) {
      return { geometry };
    }
    return { svg: SVG };
  });
  await until(() => elements.fits.textContent === "the cards");
  assert.equal(elements.camera.hidden, false);
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(requests.length, 1);

  elements["view-webgl"].checked = true;
  elements["view-webgl"].dispatch("change");
  await until(() => views.length === 1 && views[0].geometry !== null);
  assert.equal(requests.length, 2);
  assert.ok(Array.isArray(requests[1].webgl));
  const view = views[0];
  assert.equal(view.geometry, geometry);
  assert.equal(elements.grid.firstElementChild, view.canvas);
  // The canvas is the window's aspect, letterboxed in 600 by 600 pixels,
  // at the device's pixel ratio.
  assert.equal(view.canvas.style.width, "300px");
  assert.deepEqual([view.canvas.width, view.canvas.height], [600, 1200]);
  assert.deepEqual({ ...view.orbits.at(-1) }, { azimuth: 30, elevation: 20, zoom: 1, perspective: true });

  // Turning the view is the view's own work: no request reaches the Worker.
  const event = (x, y) => ({ button: 0, pointerId: 1, clientX: x, clientY: y, preventDefault() {} });
  elements.grid.dispatch("pointerdown", event(100, 100));
  for (let i = 1; i <= 10; i++) {
    elements.grid.dispatch("pointermove", event(100 + 2 * i, 100 + i));
  }
  elements.grid.dispatch("pointerup", event(120, 110));
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(requests.length, 2);
  assert.deepEqual({ ...view.orbits.at(-1) }, { azimuth: 20, elevation: 25, zoom: 1, perspective: true });

  // Back to SVG: the view turned is projected once. The WebGL view is kept,
  // so going back to it asks for nothing.
  elements["view-svg"].checked = true;
  elements["view-svg"].dispatch("change");
  await until(() => elements.grid.firstElementChild?.tagName === "IMG");
  assert.equal(requests.length, 3);
  assert.deepEqual([...requests[2].project.slice(0, 4)], [20, 25, 1, true]);
  assert.equal(view.disposed, false);
  choose(elements, "webgl");
  assert.equal(elements.grid.firstElementChild, view.canvas);
  assert.equal(requests.length, 3);
  assert.match(elements.status.textContent, /^Drawn with WebGL in \d+ ms\.$/);
});

test("a failed geometry request returns the page to SVG", async () => {
  const page = loadPage((worker, message) => {
    if (message.args !== undefined) {
      return { svg: SVG, fits: "the cards", ast: "the FrameSet", is3d: true, orbit: [30, 20, 1, 1] };
    }
    if (message.webgl !== undefined) {
      return { internal: "ReferenceError: OffscreenCanvas is not defined" };
    }
    return { svg: SVG };
  });
  const { elements, requests, workers } = page;
  await until(() => elements.fits.textContent === "the cards");
  elements["view-webgl"].checked = true;
  elements["view-webgl"].dispatch("change");
  await until(() => elements.grid.classes.has("error"));
  assert.match(elements.grid.textContent, /OffscreenCanvas is not defined$/);
  assert.equal(workers[0].terminated, true);

  // The next draw shows the SVG view, with the switch to try again, and
  // asks for no geometry.
  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => elements.grid.firstElementChild?.tagName === "IMG");
  assert.equal(elements.camera.hidden, false);
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(elements["view-webgl"].checked, false);
  assert.deepEqual(
    requests.map((r) => (r.args !== undefined ? "plot" : r.webgl !== undefined ? "webgl" : "project")),
    ["plot", "webgl", "plot"],
  );
});

test("an edit while the geometry is collected stops the Worker", async () => {
  // The Worker never answers a geometry request, as one collecting a slow
  // grid does.
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : message.webgl !== undefined ? undefined : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  assert.deepEqual(kinds(requests), ["plot", "webgl"]);
  assert.equal(elements.status.textContent, "Drawing with WebGL…");

  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => requests.length === 4);
  assert.equal(workers.length, 2);
  assert.equal(workers[0].terminated, true);
  assert.deepEqual(kinds(requests), ["plot", "webgl", "plot", "webgl"]);
});

test("collecting the geometry stops at the time limit", async () => {
  const { elements, requests, workers, views, expire } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : message.webgl !== undefined ? undefined : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  assert.deepEqual(kinds(requests), ["plot", "webgl"]);

  expire();
  assert.equal(workers[0].terminated, true);
  assert.equal(views[0].disposed, true);
  assert.match(elements.status.textContent, /^Stopped: drawing with WebGL took longer than 20 s\./);
  // The grid stays in SVG, which nothing turns now that the Worker is gone.
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(elements.camera.hidden, true);
});

test("a redraw in WebGL keeps the canvas until the new geometry", async () => {
  const first = geometryOf([-1, 1, -1, 1]);
  const second = geometryOf([-1, 1, -2, 2]);
  // The first geometry request is answered at once, the second by the test.
  let geometries = 0;
  const { elements, requests, workers, views } = loadPage((worker, message) => {
    if (message.args !== undefined) {
      return THREE_D;
    }
    if (message.webgl !== undefined) {
      return ++geometries === 1 ? { geometry: first } : undefined;
    }
    return { svg: SVG };
  });
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  await until(() => views.length === 1 && views[0].geometry === first);
  const [view] = views;
  assert.equal(elements.grid.firstElementChild, view.canvas);

  elements.fits.textContent = "";
  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => elements.fits.textContent === "the cards");
  assert.deepEqual(kinds(requests), ["plot", "webgl", "plot", "webgl"]);
  assert.equal(elements.grid.firstElementChild, view.canvas);
  assert.equal(elements.status.textContent, "Drawing with WebGL…");

  workers[0].onmessage({ data: { id: requests[3].id, geometry: second } });
  assert.equal(views.length, 1);
  assert.equal(view.disposed, false);
  assert.equal(view.geometry, second);
  assert.equal(elements.grid.firstElementChild, view.canvas);
  assert.deepEqual([view.canvas.width, view.canvas.height], [600, 1200]);
  assert.match(elements.status.textContent, /^Drawn with WebGL in \d+ ms\.$/);
});

test("a geometry error frees the WebGL view and leaves the SVG", async () => {
  const { elements, requests, views, workers } = loadPage((worker, message) =>
    message.args !== undefined
      ? THREE_D
      : message.webgl !== undefined
        ? { error: "the text could not be measured" }
        : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  await until(() => elements["view-svg"].checked);
  assert.equal(views[0].disposed, true);
  assert.equal(elements.status.textContent, "The grid could not be drawn with WebGL: the text could not be measured");
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  // The Worker still holds the grid, which the camera controls turn in SVG;
  // the SVG of the view not turned is the one drawn.
  assert.equal(workers[0].terminated, false);
  assert.equal(elements.camera.hidden, false);
  assert.deepEqual(kinds(requests), ["plot", "webgl"]);
});

test("a draw does not hide that WebGL is not available", async () => {
  const { elements, requests } = loadPage(
    (worker, message) => (message.args !== undefined ? THREE_D : { svg: SVG }),
    { webglWorks: false },
  );
  await until(() => elements.fits.textContent === "the cards");
  // WebGL picked while a redraw runs, before its grid shows.
  elements.example.value = "0";
  elements.example.dispatch("change");
  choose(elements, "webgl");
  await until(() => requests.length === 2 && elements.status.textContent !== "Drawing…");
  assert.equal(elements.status.textContent, "WebGL is not available: no WebGL context.");
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
});

test("going back to SVG while the geometry is collected shows the SVG", async () => {
  const { elements, requests, workers, views } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : message.webgl !== undefined ? undefined : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  choose(elements, "svg");
  assert.deepEqual(kinds(requests), ["plot", "webgl"]);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.match(elements.status.textContent, /^Drawn with SVG in \d+ ms\.$/);

  // The geometry, when it comes, is kept but not shown, so going back to
  // WebGL shows it with no request.
  const geometry = geometryOf([-1, 1, -1, 1]);
  workers[0].onmessage({ data: { id: requests[1].id, geometry } });
  assert.equal(views[0].geometry, geometry);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  choose(elements, "webgl");
  assert.equal(elements.grid.firstElementChild, views[0].canvas);
  assert.deepEqual(kinds(requests), ["plot", "webgl"]);
});

/** Drags on the grid by (dx, dy) pixels in `steps` moves, as a pointer does. */
function drag(elements, dx, dy, steps = 1) {
  const event = (x, y) => ({ button: 0, pointerId: 1, clientX: x, clientY: y, preventDefault() {} });
  elements.grid.dispatch("pointerdown", event(100, 100));
  for (let i = 1; i <= steps; i++) {
    elements.grid.dispatch("pointermove", event(100 + (dx * i) / steps, 100 + (dy * i) / steps));
  }
  elements.grid.dispatch("pointerup", event(100 + dx, 100 + dy));
}

/** Answers the request `request` as `worker` would. */
function answer(worker, request, reply) {
  worker.onmessage({ data: { id: request.id, ...reply } });
}

test("a 2-D grid shows the switch with WebGL disabled", async () => {
  const { elements } = loadPage((worker, message) => (message.args !== undefined ? TWO_D : undefined));
  await until(() => elements.fits.textContent === "the cards");
  assert.equal(elements.views.hidden, false);
  assert.equal(elements.camera.hidden, true);
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(elements["view-canvas"].disabled, false);
  assert.equal(elements["view-webgl"].disabled, true);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.match(elements.status.textContent, /^Drawn with SVG in \d+ ms\.$/);
});

test("Canvas draws a 2-D grid once, and flicking asks nothing more", async () => {
  const reply = bitmapOf();
  const { elements, requests } = loadPage((worker, message) => (message.args !== undefined ? TWO_D : reply));
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  assert.deepEqual(kinds(requests), ["plot", "canvas"]);
  assert.deepEqual([...requests[1].canvas], [600, 600, 2, NaN, NaN, 1, 0]);
  assert.equal(elements.status.textContent, "Drawing with Canvas…");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  const canvas = elements.grid.firstElementChild;
  assert.deepEqual(canvas.context.bitmaps, [reply.bitmap]);
  assert.equal(canvas.context.kind, "bitmaprenderer");
  assert.deepEqual([canvas.width, canvas.height], [1200, 1200]);
  assert.equal(canvas.style.width, "600px");
  assert.match(elements.status.textContent, /^Drawn with Canvas in \d+ ms\.$/);

  choose(elements, "svg");
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.match(elements.status.textContent, /^Drawn with SVG in \d+ ms\.$/);
  choose(elements, "canvas");
  assert.equal(elements.grid.firstElementChild, canvas);
  assert.match(elements.status.textContent, /^Drawn with Canvas in \d+ ms\.$/);
  assert.deepEqual(kinds(requests), ["plot", "canvas"]);
});

test("an edit in the Canvas view keeps the canvas until the new bitmap", async () => {
  const first = bitmapOf();
  let bitmaps = 0;
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? TWO_D : ++bitmaps === 1 ? first : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  const canvas = elements.grid.firstElementChild;

  elements.fits.textContent = "";
  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => elements.fits.textContent === "the cards");
  assert.deepEqual(kinds(requests), ["plot", "canvas", "plot", "canvas"]);
  assert.equal(elements.grid.firstElementChild, canvas);
  assert.equal(elements.status.textContent, "Drawing with Canvas…");

  const second = bitmapOf();
  answer(workers[0], requests[3], second);
  assert.equal(elements.grid.firstElementChild, canvas);
  assert.deepEqual(canvas.context.bitmaps, [first.bitmap, second.bitmap]);
  assert.match(elements.status.textContent, /^Drawn with Canvas in \d+ ms\.$/);
});

test("turning a 3-D grid in the Canvas view asks for one bitmap at a time", async () => {
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  assert.deepEqual([...requests[1].canvas], [600, 600, 2, 30, 20, 1, 1]);
  drag(elements, 20, 10, 10);
  assert.deepEqual(kinds(requests), ["plot", "canvas"]);

  // The bitmap of the view before the turn shows, and the turned view is
  // asked for once.
  const before = bitmapOf(600, 450);
  answer(workers[0], requests[1], before);
  const canvas = elements.grid.firstElementChild;
  assert.equal(canvas.tagName, "CANVAS");
  assert.deepEqual(canvas.context.bitmaps, [before.bitmap]);
  assert.equal(canvas.style.width, "600px");
  assert.deepEqual(kinds(requests), ["plot", "canvas", "canvas"]);
  assert.deepEqual([...requests[2].canvas], [600, 600, 2, 20, 25, 1, 1]);

  const turned = bitmapOf(600, 450);
  answer(workers[0], requests[2], turned);
  assert.deepEqual(canvas.context.bitmaps, [before.bitmap, turned.bitmap]);
  assert.deepEqual(kinds(requests), ["plot", "canvas", "canvas"]);
});

test("the three views of a 3-D grid share the camera", async () => {
  const { elements, requests, views } = loadPage((worker, message) =>
    message.args !== undefined
      ? THREE_D
      : message.webgl !== undefined
        ? { geometry: geometryOf([-1, 1, -1, 1]) }
        : message.canvas !== undefined
          ? bitmapOf()
          : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  drag(elements, 20, 10);
  await until(() => requests.length === 3);
  assert.deepEqual([...requests[2].canvas.slice(3)], [20, 25, 1, 1]);

  choose(elements, "webgl");
  await until(() => views.length === 1 && views[0].geometry !== null);
  assert.deepEqual({ ...views[0].orbits.at(-1) }, { azimuth: 20, elevation: 25, zoom: 1, perspective: true });

  choose(elements, "svg");
  assert.deepEqual(kinds(requests), ["plot", "canvas", "canvas", "webgl", "project"]);
  assert.deepEqual([...requests[4].project.slice(0, 4)], [20, 25, 1, true]);
});

test("flicking away while Canvas draws shows its bitmap only in the Canvas view", async () => {
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  choose(elements, "svg");
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");

  const reply = bitmapOf();
  answer(workers[0], requests[1], reply);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.match(elements.status.textContent, /^Drawn with SVG in \d+ ms\.$/);

  choose(elements, "canvas");
  const canvas = elements.grid.firstElementChild;
  assert.equal(canvas.tagName, "CANVAS");
  assert.deepEqual(canvas.context.bitmaps, [reply.bitmap]);
  assert.deepEqual(kinds(requests), ["plot", "canvas"]);
});

test("going back to SVG while its projection runs asks for it once", async () => {
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  drag(elements, 20, 10);
  choose(elements, "canvas");
  choose(elements, "svg");
  assert.deepEqual(kinds(requests), ["plot", "project", "canvas"]);
  answer(workers[0], requests[1], { svg: SVG });
  assert.deepEqual(kinds(requests), ["plot", "project", "canvas"]);
  assert.match(elements.status.textContent, /^Drawn with SVG in \d+ ms\.$/);
});

test("a projection asked for before WebGL failed does not hide why", async () => {
  const { elements, requests, workers } = loadPage(
    (worker, message) => (message.args !== undefined ? THREE_D : undefined),
    { webglWorks: false },
  );
  await until(() => elements.fits.textContent === "the cards");
  drag(elements, 20, 10);
  choose(elements, "webgl");
  const why = "WebGL is not available: no WebGL context.";
  assert.equal(elements.status.textContent, why);
  answer(workers[0], requests[1], { svg: SVG });
  assert.equal(elements.status.textContent, why);
  assert.deepEqual(kinds(requests), ["plot", "project"]);
  assert.equal(elements["view-webgl"].disabled, true);
  assert.equal(elements["view-webgl-label"].title, why);
});

test("a Worker that cannot measure text disables WebGL", async () => {
  const error = "this browser cannot measure text in a Worker: it has no OffscreenCanvas";
  const { elements } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : message.webgl !== undefined ? { error, unsupported: true } : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  await until(() => elements["view-svg"].checked);
  const why = `WebGL is not available: ${error}.`;
  assert.equal(elements.status.textContent, why);
  assert.equal(elements["view-webgl"].disabled, true);
  assert.equal(elements["view-webgl-label"].title, why);
});

test("Canvas found unavailable after going back to SVG says why", async () => {
  const error = "this browser cannot draw on a canvas in a Worker: it has no OffscreenCanvas";
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  choose(elements, "svg");
  answer(workers[0], requests[1], { error, unsupported: true });
  const why = `Canvas is not available: ${error}.`;
  assert.equal(elements["view-canvas"].disabled, true);
  assert.equal(elements["view-canvas-label"].title, why);
  assert.equal(elements.status.textContent, why);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
});

test("an internal error drawing with Canvas clears the status line", async () => {
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  assert.equal(elements.status.textContent, "Drawing with Canvas…");
  answer(workers[0], requests[1], { internal: "RangeError: boom" });
  assert.match(elements.grid.textContent, /^Internal error: .*\nRangeError: boom$/);
  assert.equal(elements.status.textContent, "");
});

test("an SVG view that is an error is not said to be drawn", async () => {
  const error = "astGText: Zero length up-vector supplied.";
  const { elements, requests } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : message.project !== undefined ? { error } : bitmapOf(),
  );
  await until(() => elements.fits.textContent === "the cards");
  drag(elements, 20, 10);
  await until(() => elements.grid.classes.has("error"));
  assert.equal(elements.grid.textContent, error);
  assert.equal(elements.status.textContent, "");

  choose(elements, "canvas");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  choose(elements, "svg");
  assert.equal(elements.grid.textContent, error);
  assert.equal(elements.status.textContent, "");
  assert.deepEqual(kinds(requests), ["plot", "project", "canvas"]);
});

test("the Canvas choice carries across 3-D and 2-D grids", async () => {
  let drawn = THREE_D;
  const { elements, requests } = loadPage((worker, message) =>
    message.args !== undefined ? drawn : bitmapOf(),
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");

  for (const [next, angles] of [
    [TWO_D, [NaN, NaN, 1, 0]],
    [THREE_D, [30, 20, 1, 1]],
  ]) {
    drawn = next;
    elements.fits.textContent = "";
    const asked = requests.length;
    elements.example.value = "0";
    elements.example.dispatch("change");
    await until(() => requests.length === asked + 2 && /^Drawn with Canvas/.test(elements.status.textContent));
    assert.deepEqual(kinds(requests.slice(asked)), ["plot", "canvas"]);
    assert.deepEqual([...requests.at(-1).canvas.slice(3)], angles);
    assert.equal(elements["view-canvas"].checked, true);
    assert.equal(elements.grid.firstElementChild?.tagName, "CANVAS");
  }
});

test("the Canvas and WebGL views are images with a name", async () => {
  const { elements, views } = loadPage((worker, message) =>
    message.args !== undefined
      ? THREE_D
      : message.webgl !== undefined
        ? { geometry: geometryOf([-1, 1, -1, 1]) }
        : bitmapOf(),
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  const named = (el) => [el.attributes.role, el.attributes["aria-label"]];
  assert.deepEqual(named(elements.grid.firstElementChild), ["img", "Coordinate grid of the header"]);
  choose(elements, "webgl");
  await until(() => views.length === 1 && views[0].geometry !== null);
  assert.deepEqual(named(elements.grid.firstElementChild), ["img", "Coordinate grid of the header"]);
});

test("a Canvas reply for a view turned from in SVG does not replace the SVG", async () => {
  const { elements, requests, workers, blobs } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : message.project !== undefined ? { svg: SVG } : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  choose(elements, "svg");
  const shown = blobs.size;
  drag(elements, 20, 10);
  await until(() => blobs.size > shown);
  assert.deepEqual([...requests[2].project.slice(0, 4)], [20, 25, 1, true]);

  // The SVG of the turned view stays until its Canvas view replaces it.
  choose(elements, "canvas");
  const img = elements.grid.firstElementChild;
  assert.equal(img.tagName, "IMG");
  answer(workers[0], requests[1], bitmapOf());
  assert.equal(elements.grid.firstElementChild, img);
  assert.equal(elements.status.textContent, "Drawing with Canvas…");
  assert.deepEqual(kinds(requests), ["plot", "canvas", "project", "canvas"]);
  assert.deepEqual([...requests[3].canvas.slice(3)], [20, 25, 1, 1]);

  const turned = bitmapOf();
  answer(workers[0], requests[3], turned);
  const canvas = elements.grid.firstElementChild;
  assert.equal(canvas.tagName, "CANVAS");
  assert.equal(canvas.context.bitmaps.at(-1), turned.bitmap);
  assert.match(elements.status.textContent, /^Drawn with Canvas in \d+ ms\.$/);
});

test("a Canvas reply for a view turned from in WebGL does not replace WebGL", async () => {
  const { elements, requests, workers, views } = loadPage((worker, message) =>
    message.args !== undefined
      ? THREE_D
      : message.webgl !== undefined
        ? { geometry: geometryOf([-1, 1, -1, 1]) }
        : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  choose(elements, "webgl");
  await until(() => views.length === 1 && views[0].geometry !== null);
  const gl = elements.grid.firstElementChild;
  assert.equal(gl.tagName, "CANVAS");
  drag(elements, 20, 10);

  choose(elements, "canvas");
  answer(workers[0], requests[1], bitmapOf());
  assert.equal(elements.grid.firstElementChild, gl);
  assert.equal(elements.status.textContent, "Drawing with Canvas…");
  assert.deepEqual(kinds(requests), ["plot", "canvas", "webgl", "canvas"]);
  assert.deepEqual([...requests[3].canvas.slice(3)], [20, 25, 1, 1]);
});

test("flicking away and back while Canvas draws asks once", async () => {
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  choose(elements, "svg");
  choose(elements, "canvas");
  assert.deepEqual(kinds(requests), ["plot", "canvas"]);
  assert.equal(elements.status.textContent, "Drawing with Canvas…");

  const reply = bitmapOf();
  answer(workers[0], requests[1], reply);
  assert.equal(elements.grid.firstElementChild?.tagName, "CANVAS");
  assert.match(elements.status.textContent, /^Drawn with Canvas in \d+ ms\.$/);
});

test("a browser without a canvas in Workers disables Canvas", async () => {
  const error = "this browser cannot draw on a canvas in a Worker: it has no OffscreenCanvas";
  const { elements, requests } = loadPage((worker, message) =>
    message.args !== undefined ? TWO_D : { error, unsupported: true },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements["view-svg"].checked);
  assert.equal(elements["view-canvas"].disabled, true);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.equal(elements.status.textContent, `Canvas is not available: ${error}.`);

  elements.fits.textContent = "";
  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => elements.fits.textContent === "the cards");
  assert.deepEqual(kinds(requests), ["plot", "canvas", "plot"]);
  assert.equal(elements["view-canvas"].disabled, true);
});

test("a drawing error with Canvas leaves Canvas available", async () => {
  const { elements, workers } = loadPage((worker, message) =>
    message.args !== undefined ? TWO_D : { error: "the text could not be measured" },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements["view-svg"].checked);
  assert.equal(elements["view-canvas"].disabled, false);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.equal(elements.status.textContent, "The grid could not be drawn with Canvas: the text could not be measured");
  assert.equal(workers[0].terminated, false);
});

test("drawing with Canvas stops at the time limit", async () => {
  const { elements, requests, workers, expire } = loadPage((worker, message) =>
    message.args !== undefined ? THREE_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  assert.deepEqual(kinds(requests), ["plot", "canvas"]);

  expire();
  assert.equal(workers[0].terminated, true);
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.equal(
    elements.status.textContent,
    "Stopped: drawing with Canvas took longer than 20 s. Pick Canvas again after the next edit to retry.",
  );
  assert.equal(elements.views.hidden, true);
  assert.equal(elements.camera.hidden, true);
});

test("an edit while drawing with Canvas stops the Worker", async () => {
  const { elements, requests, workers } = loadPage((worker, message) =>
    message.args !== undefined ? TWO_D : undefined,
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => requests.length === 4);
  assert.equal(workers.length, 2);
  assert.equal(workers[0].terminated, true);
  assert.deepEqual(kinds(requests), ["plot", "canvas", "plot", "canvas"]);
});

test("a 2-D grid chosen in WebGL is shown in SVG", async () => {
  let plots = 0;
  const { elements, views } = loadPage((worker, message) =>
    message.args !== undefined
      ? ++plots === 1
        ? THREE_D
        : TWO_D
      : message.webgl !== undefined
        ? { geometry: geometryOf([-1, 1, -1, 1]) }
        : { svg: SVG },
  );
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "webgl");
  await until(() => views.length === 1 && views[0].geometry !== null);

  elements.fits.textContent = "";
  elements.example.value = "0";
  elements.example.dispatch("change");
  await until(() => elements.fits.textContent === "the cards");
  assert.equal(elements["view-svg"].checked, true);
  assert.equal(elements["view-webgl"].disabled, true);
  assert.equal(elements.grid.firstElementChild?.tagName, "IMG");
  assert.equal(views[0].disposed, true);
});

test("the canvas has the SVG's size at any pixel ratio", async () => {
  const reply = { bitmap: { width: 900, height: 900 }, width: 600, height: 600 };
  const { elements, requests } = loadPage((worker, message) => (message.args !== undefined ? TWO_D : reply), {
    ratio: 1.5,
  });
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  assert.equal(requests[1].canvas[2], 1.5);
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  const canvas = elements.grid.firstElementChild;
  assert.deepEqual([canvas.width, canvas.height], [900, 900]);
  assert.equal(canvas.style.width, "600px");
  assert.equal(canvas.style.aspectRatio, "600 / 600");
});

test("the canvas keeps the box's aspect ratio when its pixels round", async () => {
  // 601 by 400 at a ratio of 1.5 is 901.5 by 600 device pixels, rounded.
  const reply = { bitmap: { width: 902, height: 600 }, width: 601, height: 400 };
  const { elements } = loadPage((worker, message) => (message.args !== undefined ? TWO_D : reply), { ratio: 1.5 });
  await until(() => elements.fits.textContent === "the cards");
  choose(elements, "canvas");
  await until(() => elements.grid.firstElementChild?.tagName === "CANVAS");
  assert.equal(elements.grid.firstElementChild.style.aspectRatio, "601 / 400");
});

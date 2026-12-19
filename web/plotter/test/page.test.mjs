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
}

const IDS = [
  "example", "header", "plot-settings", "fitschan-settings", "width", "height", "version",
  "status", "camera", "reset-view", "perspective", "view-svg", "view-webgl", "grid", "fits", "ast",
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

/**
 * plotter.js run with stand-ins: `reply(worker, message)` is a Worker's reply
 * to a request, or undefined for none. Each Worker and WebGL view the page
 * makes, every request it posts and every object URL it makes are kept.
 */
function loadPage(reply) {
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
    setTimeout,
    clearTimeout,
    devicePixelRatio: 2,
    PLOTTER_EXAMPLES: [{ name: "ONE", settings: "", version: " ", header: "SIMPLE  =                    T\n" }],
    // The smallest module: the eight bytes of its header.
    PLOTTER_WASM: "AGFzbQEAAAA=",
    PLOTTER_WORKER: "the bundled Worker script",
  });
  vm.runInContext(readFileSync(new URL("../plotter.js", import.meta.url), "utf8"), context);
  return { elements, workers, requests, views, blobs };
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

  // Back to SVG: the view turned is projected once, and the WebGL view goes
  // when the SVG shows.
  elements["view-svg"].checked = true;
  elements["view-svg"].dispatch("change");
  await until(() => elements.grid.firstElementChild?.tagName === "IMG");
  assert.equal(requests.length, 3);
  assert.deepEqual([...requests[2].project.slice(0, 4)], [20, 25, 1, true]);
  assert.equal(view.disposed, true);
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

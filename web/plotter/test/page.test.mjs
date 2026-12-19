// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// plotter.js, the page's script, run in a node:vm context with stand-ins for
// the elements of index.html and for the Worker.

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
  "status", "camera", "reset-view", "perspective", "grid", "fits", "ast",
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

test("an internal reply replaces the Worker", async () => {
  const elements = Object.fromEntries(IDS.map((id) => [id, new FakeElement(id === "grid" ? "div" : "input")]));
  elements.width.value = "600";
  elements.height.value = "600";
  const svg = '<svg xmlns="http://www.w3.org/2000/svg"/>';
  // Each Worker the page makes: the first replies to its first plot as a
  // trapped instance does, the others draw.
  const workers = [];
  class FakeWorker {
    constructor(url) {
      this.url = url;
      this.terminated = false;
      workers.push(this);
    }

    postMessage(message) {
      if (message.args === undefined) {
        return;
      }
      const reply =
        workers.indexOf(this) === 0
          ? { id: message.id, internal: "RuntimeError: unreachable" }
          : { id: message.id, svg, fits: "the cards", ast: "the FrameSet", is3d: false, orbit: [] };
      setTimeout(() => {
        if (!this.terminated) {
          this.onmessage({ data: reply });
        }
      }, 0);
    }

    terminate() {
      this.terminated = true;
    }
  }
  const blobs = new Map();
  const context = vm.createContext({
    document: {
      getElementById: (id) => elements[id],
      createElement: (tagName) => new FakeElement(tagName),
    },
    Worker: FakeWorker,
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
    PLOTTER_EXAMPLES: [{ name: "ONE", settings: "", version: " ", header: "SIMPLE  =                    T\n" }],
    // The smallest module: the eight bytes of its header.
    PLOTTER_WASM: "AGFzbQEAAAA=",
    PLOTTER_WORKER: "the bundled Worker script",
  });
  vm.runInContext(readFileSync(new URL("../plotter.js", import.meta.url), "utf8"), context);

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
  assert.equal(await blobs.get(img.src).text(), svg);
  assert.equal(elements.ast.textContent, "the FrameSet");
});

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The page's drawing Worker for Node tests: target/plotter/worker.bundle.js,
// the script tools/build_plotter.sh bundles and inlines into the page, run
// in a node:vm context standing in for the Worker's global scope. Run
// tools/build_plotter.sh first.

import { readFileSync } from "node:fs";
import vm from "node:vm";

const root = new URL("../../../", import.meta.url);
const bundle = new URL("target/plotter/worker.bundle.js", root);

// The module compiled once, as the page compiles it, and posted to each
// Worker.
const module = await WebAssembly.compile(readFileSync(new URL("js/dist/wasm/ast_js_bg.wasm", root)));

/** The text of a file, by its path from the repository root. */
export function repoText(path) {
  return readFileSync(new URL(path, root), "utf8");
}

/** The examples as the page has them: target/plotter/examples.json. */
export function examples() {
  return JSON.parse(repoText("target/plotter/examples.json"));
}

/** The example named `name`. */
export function example(name) {
  const found = examples().find((e) => e.name === name);
  if (found === undefined) {
    throw new Error(`no example ${name}`);
  }
  return found;
}

/**
 * A new Worker, sent the compiled module as the page sends it. `plot`,
 * `project`, `webgl` and `canvas` send a request with the arguments the page gives
 * them and resolve to its reply, structured-cloned as a Worker's reply is.
 * `globals` adds to the Worker's scope, for what Node lacks.
 */
export function startWorker(globals = {}) {
  const pending = new Map();
  let nextId = 0;
  const self = {
    onmessage: null,
    postMessage(reply) {
      const resolve = pending.get(reply.id);
      pending.delete(reply.id);
      resolve(structuredClone(reply));
    },
  };
  // The Worker's scope: the module's realm's WebAssembly, so the module
  // posted is a WebAssembly.Module there, and the encoders the package uses.
  const context = vm.createContext({ self, WebAssembly, TextDecoder, TextEncoder, console, ...globals });
  vm.runInContext(readFileSync(bundle, "utf8"), context, { filename: bundle.pathname });
  self.onmessage({ data: { module } });
  const send = (request) =>
    new Promise((resolve) => {
      const id = ++nextId;
      pending.set(id, resolve);
      self.onmessage({ data: { id, ...request } });
    });
  return {
    plot: (...args) => send({ args }),
    project: (...args) => send({ project: args }),
    webgl: (...args) => send({ webgl: args }),
    canvas: (...args) => send({ canvas: args }),
  };
}

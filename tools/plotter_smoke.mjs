// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Smoke test of the FITS plotter's WebAssembly build, run by
// tools/build_plotter.sh --smoke.
//
//   node tools/plotter_smoke.mjs <glue.js> <module.wasm> <examples.json> \
//        <worker.js> <date header>
//
// <glue.js> and <module.wasm> are a `wasm-bindgen --target no-modules`
// build of ast-plotter-wasm made with its smoke-test feature, the glue the
// page inlines; <examples.json> is the examples array the build script
// writes; <worker.js> is the page's drawing Worker, run here with a stand-in
// for the Worker's scope; <date header> is a header with a date axis, whose
// tick spacing reads the clock.
//
// Every example, and the date axis, must draw as the page draws them, and
// after a panic traps an instance a new one must draw again, made as the
// page makes it: the glue evaluated afresh on the module already compiled.
// The cube example must draw a 3-D grid with its viewpoint, which `project`
// messages then draw again from other viewpoints, each reply carrying its own
// request's id; after a 2-D plot a `project` message is an error.

import { readFileSync } from 'node:fs';

const [gluePath, wasmPath, examplesPath, workerPath, datePath] = process.argv.slice(2);
if (!datePath) {
  console.error(
    'usage: node plotter_smoke.mjs <glue.js> <module.wasm> <examples.json> <worker.js> <date header>',
  );
  process.exit(2);
}

// As index.html defines it: the glue, evaluated afresh at each call.
const makeWasmBindgen = new Function(`${readFileSync(gluePath, 'utf8')}\nreturn wasm_bindgen;`);
const plotterWorker = new Function(`${readFileSync(workerPath, 'utf8')}\nreturn plotterWorker;`)();
const module = await WebAssembly.compile(readFileSync(wasmPath));

let failures = 0;
function fail(message) {
  console.error(`FAIL: ${message}`);
  failures += 1;
}

// worker.js in a stand-in for a Worker's scope, sent the compiled module
// as the page sends it.
function startWorker() {
  const pending = new Map();
  let nextId = 0;
  const scope = {
    onmessage: null,
    postMessage(reply) {
      pending.get(reply.id)(reply);
      pending.delete(reply.id);
    },
  };
  plotterWorker(scope, makeWasmBindgen);
  scope.onmessage({ data: { module } });
  return (request) =>
    new Promise((resolve) => {
      const id = ++nextId;
      pending.set(id, resolve);
      scope.onmessage({ data: { id, ...request } });
    });
}

function isSvg(text) {
  return typeof text === 'string' && text.startsWith('<?xml') && text.trimEnd().endsWith('</svg>');
}

// Plots a header as the page does, returning the reply when its grid is an
// SVG document and null otherwise.
async function check(send, name, header, settings, version) {
  const reply = await send({ args: [header, settings, '', 600, 600, version, true] });
  if (reply.internal !== undefined) {
    fail(`${name}: internal error ${reply.internal}`);
  } else if (reply.svgError !== undefined) {
    fail(`${name}: ${reply.svgError}`);
  } else if (!isSvg(reply.svg)) {
    fail(`${name}: not an SVG document`);
  } else {
    console.log(`ok ${name} (${reply.svg.length} bytes of SVG)`);
    return reply;
  }
  return null;
}

// Projects the kept scene as the page does.
function project(send, azimuth, elevation, zoom, perspective) {
  return send({ project: [azimuth, elevation, zoom, perspective, 600, 600, true] });
}

const examples = JSON.parse(readFileSync(examplesPath, 'utf8'));
if (examples.length !== 9) fail(`expected 9 examples, found ${examples.length}`);

const send = startWorker();
for (const example of examples) {
  const reply = await check(send, example.name, example.header, example.settings, example.version);
  if (reply === null) continue;
  const cube = example.name === 'CUBE';
  if (reply.is3d !== cube) fail(`${example.name}: is3d is ${reply.is3d}`);
  if (reply.orbit.length !== (cube ? 4 : 0)) fail(`${example.name}: orbit is [${reply.orbit}]`);
}

// The scene kept is the last plot's. Two requests sent together reply each
// with its own id, as the page needs to drop the reply to a request it has
// superseded.
const cube = examples.find((example) => example.name === 'CUBE');
if (cube === undefined) fail('no CUBE example');
else await check(send, 'CUBE again, to project', cube.header, cube.settings, cube.version);
const [first, second] = await Promise.all([
  project(send, 30, 20, 1.5, true),
  project(send, -60, 45, 0.5, false),
]);
for (const [name, reply] of [
  ['project (30, 20, 1.5, perspective)', first],
  ['project (-60, 45, 0.5, orthographic)', second],
]) {
  if (reply.internal !== undefined) fail(`${name}: internal error ${reply.internal}`);
  else if (reply.error !== undefined) fail(`${name}: ${reply.error}`);
  else if (!isSvg(reply.svg)) fail(`${name}: not an SVG document`);
  else console.log(`ok ${name} (${reply.svg.length} bytes of SVG)`);
}
if (first.id === second.id) fail('two project requests replied with the same id');
if (first.svg !== undefined && first.svg === second.svg) fail('two viewpoints drew the same SVG');

const date = await check(send, 'date axis', readFileSync(datePath, 'utf8'), '', ' ');
if (date !== null && !/>\d{4}-\d\d-\d\d</.test(date.svg)) fail('date axis: no date label');

// The date axis is a 2-D plot, which leaves no scene to project.
const after2d = await project(send, 0, 30, 1, true);
if (after2d.error === undefined || after2d.svg !== undefined) {
  fail(`project after a 2-D plot: expected an error, got ${after2d.internal ?? 'an SVG'}`);
} else {
  console.log(`ok project after a 2-D plot is an error (${after2d.error})`);
}

const trapped = makeWasmBindgen();
await trapped({ module_or_path: module });
try {
  trapped.__trap_for_test();
  fail('__trap_for_test did not trap');
} catch (e) {
  if (!(e instanceof WebAssembly.RuntimeError)) fail(`__trap_for_test threw ${e}, not a trap`);
}
await check(startWorker(), 'a new instance after a trap', examples[0].header, examples[0].settings, ' ');

if (failures > 0) {
  console.error(`${failures} failure(s)`);
  process.exit(1);
}

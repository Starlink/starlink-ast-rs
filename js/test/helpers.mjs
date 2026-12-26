// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Shared by the package's Node tests: the module loaded, fixtures and
// expected values read, and the one comparator for transformed points.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { initSync } from "../dist/index.js";

const root = new URL("../../", import.meta.url);

// The module's bytes, read as a Node application reads them: from the file
// the package exports as starlink-ast/wasm.
initSync(readFileSync(new URL(import.meta.resolve("starlink-ast/wasm"))));

/** The text of a file, by its path from the repository root. */
export function repoText(path) {
  return readFileSync(new URL(path, root), "utf8");
}

/**
 * Asserts that `copy`, a test's copy of a function of the README less its
 * types, is the README's function of that name: the signatures alike but for
 * the README's types and the layout of their lines, and the bodies exactly.
 */
export function assertReadmeFunction(copy) {
  const readme = repoText("js/README.md");
  const head = `function ${copy.name}(`;
  const start = readme.indexOf(head);
  assert.ok(start >= 0, `the README has no ${copy.name}`);
  assert.equal(readme.indexOf(head, start + 1), -1, `the README has two of ${copy.name}`);
  const typed = readme.slice(start, readme.indexOf("\n}\n", start) + 2);
  const text = copy.toString();
  const signature = (source) => source.slice(0, source.indexOf("{\n")).replace(/\s+/g, " ");
  const untyped = signature(typed)
    .replace(/: [A-Za-z]+ $/, " ")
    .replace(/: [A-Za-z]+(?=[,)])/g, "");
  assert.equal(untyped, signature(text));
  assert.equal(typed.slice(typed.indexOf("{\n")), text.slice(text.indexOf("{\n")));
}

/** The cards of a header fixture, one per line. */
export function headerCards(path) {
  const lines = repoText(path).split("\n");
  if (lines.at(-1) === "") {
    lines.pop();
  }
  return lines;
}

/** Values given as the 16 hexadecimal digits of their bits. */
export function float64s(hexes) {
  return new Float64Array(new BigUint64Array(hexes.map((h) => BigInt(`0x${h}`))).buffer);
}

/**
 * The expected values of a fixture, from js/test/expected/, with the input
 * and forward points decoded as one Float64Array per axis.
 */
export function expected(name) {
  const data = JSON.parse(readFileSync(new URL(`expected/${name}.json`, import.meta.url), "utf8"));
  return {
    ...data,
    inputs: data.points.in.map(float64s),
    forward: data.points.forward.map(float64s),
  };
}

/** Point `i` of points held one array per axis. */
export function pointOf(axes, i) {
  return axes.map((axis) => axis[i]);
}

/** The bits of `x` as an integer that orders the values, -0 one below +0. */
function ordered(x) {
  const bits = new BigInt64Array(new Float64Array([x]).buffer)[0];
  return bits < 0n ? -(bits & 0x7fffffffffffffffn) - 1n : bits;
}

/**
 * Asserts that `actual`, one array per axis, holds the values of `expected`
 * within `ulps` units in the last place. NaN matches NaN and nothing else.
 * `ulps` comes from the expected-values file and has no default.
 */
export function assertPoints(actual, expected, ulps) {
  assert.equal(typeof ulps, "number", "assertPoints needs the tolerance in ulps");
  assert.equal(actual.length, expected.length, "the number of axes");
  for (let axis = 0; axis < expected.length; axis++) {
    assert.equal(actual[axis].length, expected[axis].length, `the length of axis ${axis + 1}`);
    for (let i = 0; i < expected[axis].length; i++) {
      const a = actual[axis][i];
      const e = expected[axis][i];
      if (Number.isNaN(a) || Number.isNaN(e)) {
        assert.ok(Number.isNaN(a) && Number.isNaN(e), `axis ${axis + 1} point ${i + 1}: ${a}, expected ${e}`);
        continue;
      }
      const d = ordered(a) - ordered(e);
      const distance = d < 0n ? -d : d;
      assert.ok(
        distance <= BigInt(ulps),
        `axis ${axis + 1} point ${i + 1}: ${a}, expected ${e}, ${distance} ulps apart where ${ulps} are allowed`,
      );
    }
  }
}

/** Arrays of numbers as Float64Arrays. */
export function f64(...arrays) {
  return arrays.map((values) => new Float64Array(values));
}

/** Plain arrays of the values in each typed array. */
export function plain(arrays) {
  return arrays.map((values) => Array.from(values));
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The package loads, transforms with NaN for bad values, and throws AstError.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { AstError, Frame, Mapping, astVersion, initSync } from "../dist/index.js";

const wasm = new URL("../dist/wasm/ast_js_bg.wasm", import.meta.url);

test("a call before initSync throws", () => {
  assert.throws(() => Mapping.zoom(2, 2.5));
});

test("after initSync the module transforms and reports errors", () => {
  initSync(readFileSync(wasm));
  assert.ok(astVersion().startsWith("ast "), astVersion());

  const out = Mapping.zoom(2, 2.5).tran([new Float64Array([1]), new Float64Array([NaN])]);
  assert.deepEqual(out.map((axis) => Array.from(axis)), [[2.5], [NaN]]);

  const frame = new Frame(2);
  let thrown;
  try {
    frame.get("Nonsense");
  } catch (e) {
    thrown = e;
  }
  assert.ok(thrown instanceof AstError, String(thrown));
  assert.equal(thrown.code, "AST__BADAT");
  assert.ok(thrown.messages.length >= 1);
  assert.equal(thrown.message, thrown.messages.join("\n"));
  assert.equal(thrown.name, "AstError");
});

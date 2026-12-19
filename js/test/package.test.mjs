// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// What `npm pack` would upload: the build, the README, and the license and
// copyright notices the library is distributed under.

import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const js = new URL("../", import.meta.url);
const root = new URL("../../", import.meta.url);

test("the package carries its build, README, license and copyright", () => {
  const [pack] = JSON.parse(
    execFileSync("npm", ["pack", "--dry-run", "--json", "--ignore-scripts"], { cwd: js, encoding: "utf8" }),
  );
  const files = new Set(pack.files.map((file) => file.path));
  for (const path of [
    "package.json",
    "README.md",
    "LICENSE",
    "COPYRIGHT",
    "dist/index.js",
    "dist/index.d.ts",
    "dist/wasm/ast_js.js",
    "dist/wasm/ast_js_bg.wasm",
  ]) {
    assert.ok(files.has(path), `${path} is not in the package`);
  }
  assert.equal(readFileSync(new URL("LICENSE", js), "utf8"), readFileSync(new URL("LICENSE", root), "utf8"));
  assert.equal(
    readFileSync(new URL("COPYRIGHT", js), "utf8"),
    readFileSync(new URL("crates/starlink-ast/COPYRIGHT", root), "utf8"),
  );
});

test("the WebAssembly module is exported as starlink-ast/wasm, for Node to read", () => {
  assert.equal(import.meta.resolve("starlink-ast/wasm"), new URL("dist/wasm/ast_js_bg.wasm", js).href);
});

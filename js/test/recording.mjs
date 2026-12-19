// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// A graphics backend for the tests: it records every call it receives and
// answers from a fixed model of text, computed in double precision and
// rounded to single precision at the end. The Rust test that writes the
// expected record, crates/ast-js/tests/expected_plot.rs, computes the same
// model in the same order, so the two agree bit for bit.

/** The height of a character at text size 1, in graphics coordinates. */
const CHAR = 0.02;

/**
 * The box of `n` characters at text size `size`, each `0.6 * CHAR * size`
 * wide and `CHAR * size` high, at (x, y) with justification `just`, turned
 * to read along the unit vector at right angles to the up vector, which
 * needs no trigonometry. The corners are bottom left, bottom right, top
 * right and top left, as the text reads.
 */
export function textBox(n, size, x, y, just, upx, upy) {
  const w = 0.6 * CHAR * size * n;
  const h = CHAR * size;
  const len = Math.sqrt(upx * upx + upy * upy);
  const ux = upx / len;
  const uy = upy / len;
  const rx = uy;
  const ry = -ux;
  const hoff = just[1] === "L" ? 0 : just[1] === "C" ? -w / 2 : -w;
  const voff = just[0] === "C" ? -h / 2 : just[0] === "T" ? -h : 0;
  const bx = x + hoff * rx + voff * ux;
  const by = y + hoff * ry + voff * uy;
  const xs = [bx, bx + w * rx, bx + w * rx + h * ux, bx + h * ux];
  const ys = [by, by + w * ry, by + w * ry + h * uy, by + h * uy];
  return { x: xs.map(Math.fround), y: ys.map(Math.fround) };
}

/**
 * A Grf that records each call in `calls` as `[name, ...args]`, a typed
 * array as a plain array, and answers from the model: characters `CHAR`
 * high, scales of 1, the capabilities "mjust" and "scales" only, and every
 * attribute of every primitive 1 until it is set.
 */
export class RecordingGrf {
  calls = [];
  attributes = new Map();

  record(name, args) {
    this.calls.push([name, ...args.map((a) => (ArrayBuffer.isView(a) ? Array.from(a) : a))]);
  }

  line(x, y) {
    this.record("line", [x, y]);
  }

  mark(x, y, type) {
    this.record("mark", [x, y, type]);
  }

  text(text, x, y, just, upx, upy) {
    this.record("text", [text, x, y, just, upx, upy]);
  }

  textExtent(text, x, y, just, upx, upy) {
    this.record("textExtent", [text, x, y, just, upx, upy]);
    return textBox(text.length, this.attributes.get("size/text") ?? 1, x, y, just, upx, upy);
  }

  charHeight() {
    this.record("charHeight", []);
    return [CHAR, CHAR];
  }

  scales() {
    this.record("scales", []);
    return [1, 1];
  }

  attr(attr, value, prim) {
    this.record("attr", [attr, value, prim]);
    const key = `${attr}/${prim}`;
    const old = this.attributes.get(key) ?? 1;
    if (value !== undefined) {
      this.attributes.set(key, value);
    }
    return old;
  }

  cap(cap, value) {
    this.record("cap", [cap, value]);
    return cap === "mjust" || cap === "scales";
  }

  fillPolygon(x, y) {
    this.record("fillPolygon", [x, y]);
  }

  beginBuffer() {
    this.record("beginBuffer", []);
  }

  endBuffer() {
    this.record("endBuffer", []);
  }

  flush() {
    this.record("flush", []);
  }
}

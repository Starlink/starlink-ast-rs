// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// Graphics backends for the tests, 2-D and 3-D: each records every call it
// receives and answers from a fixed model of text, computed in double
// precision and rounded to single precision at the end. The Rust test that
// writes the expected records, crates/ast-js/tests/expected_plot.rs, computes
// the same model in the same order, so the two agree bit for bit.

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
 * The box of `n` characters at text size `size` in the plane through `ref`
 * normal to `norm`, laid out as `textBox` lays out 2-D text: up along the
 * projection of `up` onto the plane, the baseline along up × norm. It gives
 * the corners in the same order and the left end of the baseline.
 */
export function textBox3d(n, size, ref, just, up, norm) {
  const w = 0.6 * CHAR * size * n;
  const h = CHAR * size;
  const nlen = Math.sqrt(norm[0] * norm[0] + norm[1] * norm[1] + norm[2] * norm[2]);
  const nx = norm[0] / nlen;
  const ny = norm[1] / nlen;
  const nz = norm[2] / nlen;
  const d = up[0] * nx + up[1] * ny + up[2] * nz;
  const px = up[0] - d * nx;
  const py = up[1] - d * ny;
  const pz = up[2] - d * nz;
  const plen = Math.sqrt(px * px + py * py + pz * pz);
  const ux = px / plen;
  const uy = py / plen;
  const uz = pz / plen;
  const rx = uy * nz - uz * ny;
  const ry = uz * nx - ux * nz;
  const rz = ux * ny - uy * nx;
  const hoff = just[1] === "L" ? 0 : just[1] === "C" ? -w / 2 : -w;
  const voff = just[0] === "C" ? -h / 2 : just[0] === "T" ? -h : 0;
  const bx = ref[0] + hoff * rx + voff * ux;
  const by = ref[1] + hoff * ry + voff * uy;
  const bz = ref[2] + hoff * rz + voff * uz;
  const xs = [bx, bx + w * rx, bx + w * rx + h * ux, bx + h * ux];
  const ys = [by, by + w * ry, by + w * ry + h * uy, by + h * uy];
  const zs = [bz, bz + w * rz, bz + w * rz + h * uz, bz + h * uz];
  return {
    x: xs.map(Math.fround),
    y: ys.map(Math.fround),
    z: zs.map(Math.fround),
    baseline: [bx, by, bz].map(Math.fround),
  };
}

/**
 * What the recording backends share: each call kept in `calls` as
 * `[name, ...args]`, a typed array as a plain array; every attribute of
 * every primitive 1 until it is set; and the capabilities "mjust" and
 * "scales" only.
 */
class Recorder {
  calls = [];
  attributes = new Map();

  record(name, args) {
    this.calls.push([name, ...args.map((a) => (ArrayBuffer.isView(a) ? Array.from(a) : a))]);
  }

  /** The text size the model lays text out at. */
  textSize() {
    return this.attributes.get("size/text") ?? 1;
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

  flush() {
    this.record("flush", []);
  }
}

/** A Grf answering from the model: characters `CHAR` high and scales of 1. */
export class RecordingGrf extends Recorder {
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
    return textBox(text.length, this.textSize(), x, y, just, upx, upy);
  }

  charHeight() {
    this.record("charHeight", []);
    return [CHAR, CHAR];
  }

  scales() {
    this.record("scales", []);
    return [1, 1];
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
}

/** A Grf3D answering from the model: characters `CHAR` high. */
export class RecordingGrf3D extends Recorder {
  line(x, y, z) {
    this.record("line", [x, y, z]);
  }

  mark(x, y, z, type, norm) {
    this.record("mark", [x, y, z, type, norm]);
  }

  text(text, ref, just, up, norm) {
    this.record("text", [text, ref, just, up, norm]);
  }

  textExtent(text, ref, just, up, norm) {
    this.record("textExtent", [text, ref, just, up, norm]);
    return textBox3d(text.length, this.textSize(), ref, just, up, norm);
  }

  charHeight() {
    this.record("charHeight", []);
    return CHAR;
  }
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// A Grf3D that draws nothing and collects what a Plot3D draws, as arrays
// the page's WebGL view draws on the main thread.
//
// Text is laid out as the library's 3-D backends lay it out (LogGrf3d and
// SceneGrf3d): in the text's own plane, along its baseline and up
// directions, as a box padded by a tenth of the character height at each
// end. Only the measurement differs, which is a function the page gives.
// The library does this arithmetic in single precision, so every operation
// here is rounded to single precision with Math.fround, in the library's
// order: with LogGrf3d's character model as the measure, the boxes are
// LogGrf3d's to the bit.

const f = Math.fround;

// AST__BAD, which leaves an attribute unchanged.
const BAD = -Number.MAX_VALUE;

const ATTRIBUTES = ["style", "width", "size", "font", "colour"];
const PRIMITIVES = ["text", "line", "mark"];

function vectorProduct(a, b) {
  return [
    f(f(a[1] * b[2]) - f(a[2] * b[1])),
    f(f(a[2] * b[0]) - f(a[0] * b[2])),
    f(f(a[0] * b[1]) - f(a[1] * b[0])),
  ];
}

/** `a` scaled to unit length, or null when its length is not above zero. */
function unit(a) {
  const length = f(Math.sqrt(f(f(f(a[0] * a[0]) + f(a[1] * a[1])) + f(a[2] * a[2]))));
  if (!(length > 0)) {
    return null;
  }
  return [f(a[0] / length), f(a[1] / length), f(a[2] / length)];
}

/**
 * The unit vectors along the text plane's baseline and up directions: the
 * baseline across `up` and `norm`, and up the projection of `up` onto the
 * plane. The up direction is formed from the baseline before the baseline
 * is scaled, as the library forms it.
 */
function textAxes(up, norm) {
  const tz = unit(norm);
  if (tz === null) {
    throw new Error("textExtent: Zero length normal vector supplied.");
  }
  const across = vectorProduct(up, tz);
  const tx = unit(across);
  const ty = unit(vectorProduct(tz, across));
  if (tx === null || ty === null) {
    throw new Error(
      "textExtent: Zero length up-vector supplied (or the up-vector is parallel to the normal vector).",
    );
  }
  return [tx, ty];
}

/**
 * A Grf3D collecting polylines, markers and texts for WebGL.
 *
 * `measure(text, size, font)` gives a text's `width`, `ascent` and
 * `descent` in character heights, for a text size at which a character is
 * `size` heights high. `charHeight` is the height of a character, in world
 * units, at a text size of 1.
 */
export class CollectingGrf3D {
  #measure;
  #charHeight;
  #attributes = Object.fromEntries(ATTRIBUTES.map((a) => [a, Object.fromEntries(PRIMITIVES.map((p) => [p, 1]))]));
  #lines = [];
  #lineColours = [];
  #markPositions = [];
  #markNorms = [];
  #markTypes = [];
  #markSizes = [];
  #markColours = [];
  #texts = [];

  constructor(measure, charHeight) {
    this.#measure = measure;
    this.#charHeight = f(charHeight);
  }

  /** The text size, a size at or below zero counting as 1. */
  #textSize() {
    const size = this.#attributes.size.text;
    return size <= 0 ? 1 : size;
  }

  line(x, y, z) {
    const colour = this.#attributes.colour.line;
    for (let i = 1; i < x.length; i++) {
      this.#lines.push(x[i - 1], y[i - 1], z[i - 1], x[i], y[i], z[i]);
      this.#lineColours.push(colour, colour);
    }
  }

  mark(x, y, z, type, norm) {
    for (let i = 0; i < x.length; i++) {
      this.#markPositions.push(x[i], y[i], z[i]);
      this.#markNorms.push(norm[0], norm[1], norm[2]);
      this.#markTypes.push(type);
      this.#markSizes.push(this.#attributes.size.mark);
      this.#markColours.push(this.#attributes.colour.mark);
    }
  }

  text(text, ref, just, up, norm) {
    if (text === "") {
      return;
    }
    this.#texts.push({
      text,
      ref,
      up,
      norm,
      just,
      size: this.#attributes.size.text,
      colour: this.#attributes.colour.text,
      box: this.#box(text, ref, just, up, norm),
    });
  }

  textExtent(text, ref, just, up, norm) {
    if (text === "") {
      return { x: [0, 0, 0, 0], y: [0, 0, 0, 0], z: [0, 0, 0, 0], baseline: [0, 0, 0] };
    }
    return this.#box(text, ref, just, up, norm);
  }

  /**
   * The box `text` occupies: its corners anticlockwise from the bottom left
   * as seen from the front of its plane, and the left end of its baseline.
   * Vertically only the top, centre and baseline are known, so a bottom
   * justification is the centre.
   */
  #box(text, ref, just, up, norm) {
    const vertical = "TCB".includes(just[0]) ? just[0] : "C";
    const horizontal = just[1];
    const [tx, ty] = textAxes(up, norm);

    const size = this.#textSize();
    const measured = this.#measure(text, size, this.#attributes.font.text);
    const above = f(measured.ascent);
    const below = f(-measured.descent);
    const width = f(f(measured.width) + f(f(0.2) * above));

    // The offset of the box's centre from the reference point.
    let cx = 0;
    let cy = 0;
    if (vertical === "B") {
      cy = f(0.5 * f(above + below));
    } else if (vertical === "T") {
      cy = f(-0.5 * f(above - below));
    } else {
      cy = f(0.5 * below);
    }
    if (horizontal === "L") {
      cx = f(0.5 * width);
    } else if (horizontal === "R") {
      cx = f(-0.5 * width);
    }
    const halfWidth = f(0.5 * width);
    const halfHeight = f(0.5 * f(above - below));

    // World units per character height.
    const s = this.#charHeight;
    const along = (i, u, v) => f(s * f(f(u * tx[i]) + f(v * ty[i])));
    const centre = [0, 1, 2].map((i) => f(ref[i] + along(i, cx, cy)));
    const corners = [0, 1, 2].map((i) => {
      const w = f(f(s * halfWidth) * tx[i]);
      const h = f(f(s * halfHeight) * ty[i]);
      return [f(f(centre[i] - w) - h), f(f(centre[i] + w) - h), f(f(centre[i] + w) + h), f(f(centre[i] - w) + h)];
    });
    const baselineX = f(cx - halfWidth);
    const baselineY = f(cy - f(0.5 * f(above + below)));
    return {
      x: corners[0],
      y: corners[1],
      z: corners[2],
      baseline: [0, 1, 2].map((i) => f(ref[i] + along(i, baselineX, baselineY))),
    };
  }

  charHeight() {
    return f(this.#textSize() * this.#charHeight);
  }

  attr(attr, value, prim) {
    const values = this.#attributes[attr];
    const old = values[prim];
    if (value !== undefined && value !== BAD) {
      values[prim] = value;
    }
    return old;
  }

  cap() {
    return false;
  }

  flush() {}

  /**
   * What was drawn: each polyline as its segments, end to end, with a
   * colour per vertex; each marker's position, plane normal, type, size and
   * colour; and each text with its arguments, its size and colour, and its
   * box. The arrays can be transferred to another thread.
   */
  result() {
    return {
      lines: Float32Array.from(this.#lines),
      lineColours: Float32Array.from(this.#lineColours),
      marks: {
        positions: Float32Array.from(this.#markPositions),
        norms: Float32Array.from(this.#markNorms),
        types: Int32Array.from(this.#markTypes),
        sizes: Float32Array.from(this.#markSizes),
        colours: Float32Array.from(this.#markColours),
      },
      texts: this.#texts,
    };
  }
}

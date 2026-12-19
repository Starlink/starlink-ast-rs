// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

import type { Grf, GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox } from "./wasm/ast_js.js";

/** A canvas 2-D context, on a page or in a Worker. */
type Context2D = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/** The options of a `CanvasGrf`; each not given is its default. */
export interface CanvasGrfOptions {
  /**
   * CSS colours, indexed by the `Colour` attribute. By default PGPLOT's first
   * 16 colour indices as its PostScript devices draw them on a white page:
   * 0 white, 1 black, 2 red, 3 green, 4 blue, and so on.
   */
  colours?: string[];
  /**
   * CSS font families, indexed by the `Font` attribute. By default PGPLOT's
   * four fonts as near as a family gives them: 1 sans-serif, 2 and 3 serif,
   * 4 cursive.
   */
  fonts?: string[];
  /** Glyphs, indexed by marker type. By default PGPLOT's types 0 to 18 as Unicode characters. */
  markers?: string[];
  /** The height of text at `Size` 1, in pixels: 14 unless given. */
  fontSize?: number;
  /** The width of lines at `Width` 1, in pixels: 1 unless given. */
  lineWidth?: number;
  /** The colour `fillPolygon` fills with: the colour list's entry 0 unless given. */
  background?: string;
  /**
   * Whether graphics coordinates 0 to 1 span the canvas each way, with y
   * running up, as an `SvgGrf`'s span its image, rather than being the
   * canvas's pixels: false unless given. A `Scene` is projected in graphics
   * coordinates 0 to 1, so a canvas it is projected onto wants this. The two
   * axes still have equal scales, so a Plot drawing on a canvas that is not
   * square turns text along a sloping line as if the canvas were square, as
   * it does on an `SvgGrf` without `equalAspect`; a Plot whose graphics box
   * is given in pixels turns it along the line as drawn.
   */
  unitSquare?: boolean;
}

// PGPLOT's colour indices 0 to 15, with 0 and 1 swapped as on its PostScript
// devices, so that the default colour, 1, shows on a white page.
const PGPLOT_COLOURS = [
  "#ffffff", "#000000", "#ff0000", "#00ff00", "#0000ff", "#00ffff", "#ff00ff", "#ffff00",
  "#ff8000", "#80ff00", "#00ff80", "#0080ff", "#8000ff", "#ff0080", "#555555", "#aaaaaa",
];

// PGPLOT has no font 0; normal, roman, italic and script are 1 to 4.
const PGPLOT_FONTS = ["sans-serif", "sans-serif", "serif", "serif", "cursive"];

// PGPLOT's marker types 0 to 18.
const PGPLOT_MARKERS = [
  "□", "·", "+", "*", "○", "×", "□", "△", "⊕", "⊙", "⟡", "◇", "☆", "▲", "✙", "✡", "■", "●", "★",
];

// PGPLOT's line styles 1 to 5 as dash patterns, in multiples of the line's
// width: full, dashed, dash-dot, dotted and dash-dot-dot-dot.
const DASHES = [[], [8, 5], [8, 4, 2, 4], [2, 4], [8, 4, 2, 4, 2, 4, 2, 4]];

/** The entry `index` of `list`, or its entry 1 when there is none, as PGPLOT substitutes colour 1. */
function entry(list: readonly string[], index: number): string {
  return list[Math.round(index)] ?? list[1] ?? list[0] ?? "";
}

/** Where text lies: its baseline's start, its directions and its size, in pixels with y up. */
interface Layout {
  /** The left end of the baseline. */
  x: number;
  y: number;
  /** The unit up vector. */
  ux: number;
  uy: number;
  width: number;
  ascent: number;
  descent: number;
}

/**
 * A backend drawing on a canvas 2-D context, for a Plot's drawing methods.
 *
 * Graphics coordinates are the canvas's pixels with y running up from the
 * bottom edge, so a Plot's graphics box is given in pixels; with the option
 * `unitSquare` they run from 0 to 1 across the canvas each way instead. Either
 * way the up vector of a text is a direction on the canvas, as an `SvgGrf`
 * reads it and as a projected `Scene` gives it, and `scales` answers that the
 * two axes have equal scales. The backend flips y in its own arithmetic and
 * leaves the context as it found it: every drawing call saves and restores
 * the context's state around what it sets.
 *
 * Text is measured with the context's `measureText`, and drawn as measured,
 * so labels fit where the Plot lays them out. Clearing the canvas before a
 * drawing is the caller's. On a display whose `devicePixelRatio` is not 1,
 * a canvas sized in device pixels wants `fontSize` and `lineWidth` scaled by
 * it.
 */
export class CanvasGrf implements Grf {
  readonly #context: Context2D;
  readonly #colours: readonly string[];
  readonly #fonts: readonly string[];
  readonly #markers: readonly string[];
  readonly #fontSize: number;
  readonly #lineWidth: number;
  readonly #background: string;
  readonly #unitSquare: boolean;
  readonly #attributes: Record<GrfPrimitive, Map<GrfAttr, number>> = {
    text: new Map(),
    line: new Map(),
    mark: new Map(),
  };

  constructor(context: Context2D, options: CanvasGrfOptions = {}) {
    this.#context = context;
    this.#colours = options.colours ?? PGPLOT_COLOURS;
    this.#fonts = options.fonts ?? PGPLOT_FONTS;
    this.#markers = options.markers ?? PGPLOT_MARKERS;
    this.#fontSize = options.fontSize ?? 14;
    this.#lineWidth = options.lineWidth ?? 1;
    this.#background = options.background ?? this.#colours[0] ?? "#ffffff";
    this.#unitSquare = options.unitSquare ?? false;
  }

  /** The pixel x of graphics x. */
  #pixelX(x: number): number {
    return this.#unitSquare ? x * this.#context.canvas.width : x;
  }

  /** The pixel y, counted up from the bottom edge, of graphics y. */
  #pixelY(y: number): number {
    return this.#unitSquare ? y * this.#context.canvas.height : y;
  }

  /** The canvas's y, counted down from the top edge, of graphics y. */
  #y(y: number): number {
    return this.#context.canvas.height - this.#pixelY(y);
  }

  /** An attribute's value: 1 until it is set, as each is in PGPLOT. */
  #get(attr: GrfAttr, prim: GrfPrimitive): number {
    return this.#attributes[prim].get(attr) ?? 1;
  }

  /** The size in pixels of a primitive's font. */
  #em(prim: GrfPrimitive): number {
    const size = this.#get("size", prim);
    return this.#fontSize * (size > 0 ? size : 1);
  }

  /** The CSS font of a primitive. */
  #font(prim: GrfPrimitive): string {
    return `${this.#em(prim)}px ${entry(this.#fonts, this.#get("font", prim))}`;
  }

  /**
   * The width of `text` in the text font, which the context must have, and
   * the font's ascent and descent: an em and a quarter em where the browser
   * does not give them (Firefox before 116).
   */
  #measure(text: string): { width: number; ascent: number; descent: number } {
    const metrics = this.#context.measureText(text);
    const em = this.#em("text");
    return {
      width: metrics.width,
      ascent: metrics.fontBoundingBoxAscent ?? em,
      descent: metrics.fontBoundingBoxDescent ?? em / 4,
    };
  }

  /** The colour of a primitive. */
  #colour(prim: GrfPrimitive): string {
    return entry(this.#colours, this.#get("colour", prim));
  }

  /**
   * Where `text` lies, justified by `just` about the pixel (x, y), y up, with
   * its up direction along (upx, upy); measured in the text font, which the
   * context must have.
   */
  #layout(text: string, x: number, y: number, just: Justification, upx: number, upy: number): Layout {
    const length = Math.hypot(upx, upy);
    if (!(length > 0) || !Number.isFinite(length)) {
      throw new RangeError(`the up vector (${upx}, ${upy}) has no direction`);
    }
    const ux = upx / length;
    const uy = upy / length;
    const { width, ascent, descent } = this.#measure(text);
    // Along the baseline, which runs at right angles clockwise from up.
    const along = just[1] === "C" ? -width / 2 : just[1] === "R" ? -width : 0;
    // Along up, from the reference point to the baseline.
    const above =
      just[0] === "M" ? descent : just[0] === "C" ? -(ascent - descent) / 2 : just[0] === "T" ? -ascent : 0;
    return { x: x + along * uy + above * ux, y: y - along * ux + above * uy, ux, uy, width, ascent, descent };
  }

  line(x: Float32Array, y: Float32Array): void {
    if (x.length < 2) {
      return;
    }
    const context = this.#context;
    const style = Math.round(this.#get("style", "line"));
    const scale = this.#get("width", "line");
    const width = this.#lineWidth * (scale > 0 ? scale : 1);
    context.save();
    try {
      context.strokeStyle = this.#colour("line");
      context.lineWidth = width;
      context.setLineDash((DASHES[style - 1] ?? DASHES[0]).map((d) => d * width));
      context.beginPath();
      context.moveTo(this.#pixelX(x[0]), this.#y(y[0]));
      for (let i = 1; i < x.length; i++) {
        context.lineTo(this.#pixelX(x[i]), this.#y(y[i]));
      }
      context.stroke();
    } finally {
      context.restore();
    }
  }

  mark(x: Float32Array, y: Float32Array, type: number): void {
    const context = this.#context;
    const glyph = entry(this.#markers, type);
    context.save();
    try {
      context.font = this.#font("mark");
      context.fillStyle = this.#colour("mark");
      context.textAlign = "center";
      context.textBaseline = "middle";
      for (let i = 0; i < x.length; i++) {
        context.fillText(glyph, this.#pixelX(x[i]), this.#y(y[i]));
      }
    } finally {
      context.restore();
    }
  }

  text(text: string, x: number, y: number, just: Justification, upx: number, upy: number): void {
    if (text === "") {
      return;
    }
    const context = this.#context;
    context.save();
    try {
      context.font = this.#font("text");
      const layout = this.#layout(text, this.#pixelX(x), this.#pixelY(y), just, upx, upy);
      context.fillStyle = this.#colour("text");
      context.textAlign = "left";
      context.textBaseline = "alphabetic";
      context.translate(layout.x, context.canvas.height - layout.y);
      // The canvas's angle of the baseline, clockwise with y down.
      const angle = Math.atan2(layout.ux, layout.uy);
      if (angle !== 0) {
        context.rotate(angle);
      }
      context.fillText(text, 0, 0);
    } finally {
      context.restore();
    }
  }

  textExtent(text: string, x: number, y: number, just: Justification, upx: number, upy: number): TextBox {
    if (text === "") {
      return { x: [0, 0, 0, 0], y: [0, 0, 0, 0] };
    }
    const context = this.#context;
    context.save();
    let layout: Layout;
    try {
      context.font = this.#font("text");
      layout = this.#layout(text, this.#pixelX(x), this.#pixelY(y), just, upx, upy);
    } finally {
      context.restore();
    }
    const { ux, uy, width, ascent, descent } = layout;
    const height = ascent + descent;
    // Bottom left, then round as the text reads.
    const x0 = layout.x - descent * ux;
    const y0 = layout.y - descent * uy;
    const x1 = x0 + width * uy;
    const y1 = y0 - width * ux;
    const [sx, sy] = this.#pixelsPerUnit();
    return {
      x: [x0 / sx, x1 / sx, (x1 + height * ux) / sx, (x0 + height * ux) / sx],
      y: [y0 / sy, y1 / sy, (y1 + height * uy) / sy, (y0 + height * uy) / sy],
    };
  }

  /** The pixels a graphics unit spans along x and along y. */
  #pixelsPerUnit(): [number, number] {
    const canvas = this.#context.canvas;
    return this.#unitSquare ? [canvas.width, canvas.height] : [1, 1];
  }

  charHeight(): [number, number] {
    const context = this.#context;
    context.save();
    try {
      context.font = this.#font("text");
      const { ascent, descent } = this.#measure("0");
      const height = ascent + descent;
      // Along x for text with a vertical baseline, along y for horizontal.
      const [sx, sy] = this.#pixelsPerUnit();
      return [height / sx, height / sy];
    } finally {
      context.restore();
    }
  }

  scales(): [number, number] {
    return [1, 1];
  }

  attr(attr: GrfAttr, value: number | undefined, prim: GrfPrimitive): number {
    const old = this.#get(attr, prim);
    if (value !== undefined) {
      this.#attributes[prim].set(attr, value);
    }
    return old;
  }

  cap(cap: GrfCap, _value: number): boolean {
    return cap === "scales" || cap === "mjust" || cap === "unicode";
  }

  fillPolygon(x: Float32Array, y: Float32Array): void {
    if (x.length < 3) {
      return;
    }
    const context = this.#context;
    context.save();
    try {
      context.fillStyle = this.#background;
      context.beginPath();
      context.moveTo(this.#pixelX(x[0]), this.#y(y[0]));
      for (let i = 1; i < x.length; i++) {
        context.lineTo(this.#pixelX(x[i]), this.#y(y[i]));
      }
      context.closePath();
      context.fill();
    } finally {
      context.restore();
    }
  }
}

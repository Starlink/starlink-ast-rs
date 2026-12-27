// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The plotter's WebGL view of a 3-D grid: the polylines, markers and texts
// the Worker's CollectingGrf3D collected, drawn on the GPU and turned there,
// with no further work in the Worker.
//
// The view looks at the grid as the SVG view's camera does: from an orbit
// about the cube's center, at the automatic orbit's distance, onto a screen
// as far from the eye (or orthographically), through the automatic window
// scaled by the zoom. Unlike the SVG view, text lies in its own plane, as a
// texture of the strings drawn with the font the Worker measured them in.
// Like the library's 3-D backends, the view draws a text it sees from
// behind or upside down in the box that makes it read normally, choosing
// among the boxes the Worker laid out as the view turns.
//
// tools/build_plotter.sh bundles this module as the global PlotterWebGL.

// The font texts are measured and drawn in, as SvgGrf names it.
export const FONT = "sans-serif";

// The colours of colour indices 0 to 15, as SvgGrf draws them: PLplot's
// colour map 0. Any other index draws in colour 1. Colour 0 is the
// background.
export const PLPLOT_COLOURS = [
  "#000000", "#ff0000", "#ffff00", "#00ff00", "#7fffd4", "#ffc0cb", "#f5deb3", "#808080",
  "#a52a2a", "#0000ff", "#8a2be2", "#00ffff", "#f0e68c", "#fa8072", "#c0c0c0", "#ffffff",
];

// PLPLOT_COLOURS as red, green and blue, each 0 to 1.
const CMAP0 = PLPLOT_COLOURS.map((hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255));

/** The red, green and blue of colour index `index`, each 0 to 1. */
function rgb(index) {
  const i = Math.round(index);
  return CMAP0[i] ?? CMAP0[1];
}

// The pixel size strings are drawn at in the texture.
const ATLAS_PX = 48;
// The width of the texture's rows, unless a string is wider.
const ATLAS_WIDTH = 2048;
// The pixels between strings in the texture, so that the smaller copies
// the GPU reads distant text from do not mix neighbours.
const ATLAS_GAP = 8;

/** The smallest power of two at least `n`, as mipmaps need in WebGL 1. */
function powerOfTwo(n) {
  return 2 ** Math.ceil(Math.log2(Math.max(1, n)));
}

/**
 * The width, ascent and descent of `text` in ems of FONT, as the Worker
 * measures it: an ascent of one em and a descent of a quarter em when the
 * browser does not give the font's own.
 */
export function measureEms(context, text) {
  const metrics = context.measureText(text);
  const px = ATLAS_PX;
  return {
    width: metrics.width / px,
    ascent: (metrics.fontBoundingBoxAscent ?? px) / px,
    descent: (metrics.fontBoundingBoxDescent ?? px / 4) / px,
  };
}

/** A 2-D context of `canvas` set to draw and measure in FONT at ATLAS_PX. */
export function fontContext(canvas) {
  const context = canvas.getContext("2d");
  context.font = `${ATLAS_PX}px ${FONT}`;
  return context;
}

const LINE_VERTEX = `
attribute vec3 position;
attribute vec3 colour;
uniform mat4 matrix;
varying vec3 vColour;
void main() {
  gl_Position = matrix * vec4(position, 1.0);
  gl_PointSize = 4.0;
  vColour = colour;
}`;

const LINE_FRAGMENT = `
precision mediump float;
varying vec3 vColour;
void main() {
  gl_FragColor = vec4(vColour, 1.0);
}`;

const TEXT_VERTEX = `
attribute vec3 position;
attribute vec2 uv;
attribute vec3 colour;
uniform mat4 matrix;
varying vec2 vUv;
varying vec3 vColour;
void main() {
  gl_Position = matrix * vec4(position, 1.0);
  vUv = uv;
  vColour = colour;
}`;

const TEXT_FRAGMENT = `
precision mediump float;
uniform sampler2D atlas;
varying vec2 vUv;
varying vec3 vColour;
void main() {
  // Read from a copy of the strings twice the size the mipmap filter
  // would choose, so that small text keeps the strength of its strokes.
  float coverage = texture2D(atlas, vUv, -1.0).a;
  if (coverage == 0.0) discard;
  gl_FragColor = vec4(vColour, coverage);
}`;

function compile(gl, type, source) {
  const shader = gl.createShader(type);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    throw new Error(`WebGL shader: ${gl.getShaderInfoLog(shader)}`);
  }
  return shader;
}

function link(gl, vertex, fragment) {
  const program = gl.createProgram();
  const shaders = [compile(gl, gl.VERTEX_SHADER, vertex), compile(gl, gl.FRAGMENT_SHADER, fragment)];
  for (const shader of shaders) {
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  for (const shader of shaders) {
    gl.deleteShader(shader);
  }
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    throw new Error(`WebGL program: ${gl.getProgramInfoLog(program)}`);
  }
  return program;
}

const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
function unit(a) {
  const length = Math.hypot(a[0], a[1], a[2]);
  return [a[0] / length, a[1] / length, a[2] / length];
}

/**
 * The camera of `orbit` about `center` at `distance`, as the package's
 * Orbit.camera makes it: the eye at the orbit's azimuth and elevation,
 * looking at the center with world z up. `u`, `v` and `w` are its
 * horizontal, up and viewing axes.
 */
function camera(orbit, center, distance) {
  const az = (orbit.azimuth * Math.PI) / 180;
  const el = (orbit.elevation * Math.PI) / 180;
  const eye = [
    center[0] + distance * Math.cos(el) * Math.cos(az),
    center[1] + distance * Math.cos(el) * Math.sin(az),
    center[2] + distance * Math.sin(el),
  ];
  const w = unit(sub(center, eye));
  const v = unit(cross(cross(w, [0, 0, 1]), w));
  const u = unit(cross(v, w));
  return { eye, u, v, w };
}

/**
 * The matrix, column by column, taking world coordinates to WebGL's clip
 * coordinates for the camera of `orbit` about `center` at `distance`, and
 * the window `[x1, x2, y1, y2]` scaled by `orbit.zoom` about its center.
 *
 * The screen is as far from the eye as the center is, or there is none for
 * an orthographic view. A point whose offset from the eye is (u, v, w) along
 * the camera's axes lies on the screen at (-s u / w, s v / w), s the screen
 * distance, or at (-u, v) orthographically. Clip coordinates hold those
 * before the division by w, which the GPU does, so lines are clipped where
 * they pass behind the eye.
 */
export function viewMatrix(orbit, center, distance, window) {
  const { eye, u, v, w } = camera(orbit, center, distance);
  // Each as a row acting on (x, y, z, 1).
  const row = (axis) => [axis[0], axis[1], axis[2], -dot(axis, eye)];
  const [U, V, W] = [row(u), row(v), row(w)];
  const one = [0, 0, 0, 1];

  const [x1, x2, y1, y2] = window;
  const zoom = orbit.zoom;
  const [cx, cy] = [(x1 + x2) / 2, (y1 + y2) / 2];
  const [hx, hy] = [((x2 - x1) / 2) * zoom, ((y2 - y1) / 2) * zoom];

  // x on the screen maps to (x - cx) / hx in clip coordinates, and y to
  // (y - cy) / hy.
  const s = orbit.perspective ? distance : 0;
  const depth = s === 0 ? one : W;
  const clipX = [0, 1, 2, 3].map((i) => ((s === 0 ? -U[i] : -s * U[i]) - cx * depth[i]) / hx);
  const clipY = [0, 1, 2, 3].map((i) => ((s === 0 ? V[i] : s * V[i]) - cy * depth[i]) / hy);
  // Every point at clip depth zero: nothing is hidden or clipped by depth.
  const rows = [clipX, clipY, [0, 0, 0, 0], depth];
  const matrix = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      matrix[c * 4 + r] = rows[r][c];
    }
  }
  return matrix;
}

/**
 * A WebGL view of a 3-D grid on `canvas`, which the caller sizes.
 *
 * Throws when the browser gives no WebGL context.
 */
export class WebGLView {
  #canvas;
  #gl;
  #lines;
  #text;
  #buffers = [];
  #texture = null;
  #geometry = null;
  #orbit = null;
  #counts = { lines: 0, marks: 0, texts: 0 };
  // Each text's normal, its up direction in its plane, its reference point
  // and its boxes' corners, six vertices of two triangles a box.
  #textQuads = [];
  #textPositions = new Float32Array(0);

  constructor(canvas) {
    // Opaque, so that blending text over the background leaves no pixel of
    // the canvas part-transparent over the page.
    const gl = canvas.getContext("webgl", { antialias: true, alpha: false });
    if (gl === null) {
      throw new Error("this browser gives the page no WebGL context");
    }
    this.#canvas = canvas;
    this.#gl = gl;
    this.#lines = link(gl, LINE_VERTEX, LINE_FRAGMENT);
    this.#text = link(gl, TEXT_VERTEX, TEXT_FRAGMENT);
  }

  /** Draws `geometry`, a reply of the Worker, replacing what was drawn. */
  setGeometry(geometry) {
    const gl = this.#gl;
    this.#release();
    this.#geometry = geometry;

    // Lines and markers: positions and a colour per vertex.
    const lineColours = Float32Array.from(Array.from(geometry.lineColours, rgb).flat());
    const marks = geometry.marks;
    const markColours = Float32Array.from(Array.from(marks.colours, rgb).flat());
    this.#counts.lines = geometry.lines.length / 3;
    this.#counts.marks = marks.positions.length / 3;
    this.#lineBuffers = [this.#buffer(geometry.lines), this.#buffer(lineColours)];
    this.#markBuffers = [this.#buffer(marks.positions), this.#buffer(markColours)];

    // Texts: two triangles each over the box the camera reads it in,
    // textured from one canvas of the strings. A box's corners run
    // anticlockwise from its bottom left, so the string's start is at the
    // first whichever box is drawn.
    const atlas = this.#atlas(geometry.texts);
    const uvs = [];
    const colours = [];
    const triangles = [0, 1, 2, 0, 2, 3];
    this.#textQuads = geometry.texts.map((item, i) => {
      const [u0, v0, u1, v1] = atlas.cells[i];
      const cornerUv = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
      for (const c of triangles) {
        uvs.push(...cornerUv[c]);
        colours.push(...rgb(item.colour));
      }
      return {
        norm: item.norm,
        up: cross(item.norm, cross(item.up, item.norm)),
        ref: item.ref,
        boxes: item.boxes.map((box) => triangles.flatMap((c) => [box.x[c], box.y[c], box.z[c]])),
      };
    });
    this.#counts.texts = this.#textQuads.length * triangles.length;
    this.#textPositions = new Float32Array(this.#counts.texts * 3);
    this.#textBuffers = [
      this.#buffer(this.#textPositions, gl.DYNAMIC_DRAW),
      this.#buffer(Float32Array.from(uvs)),
      this.#buffer(Float32Array.from(colours)),
    ];
    this.#texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, this.#texture);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, atlas.canvas);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    this.#draw();
  }

  /**
   * Turns the view to `{ azimuth, elevation, zoom, perspective }`: the
   * angles in degrees, and the automatic window scaled by `zoom`.
   */
  setOrbit(orbit) {
    this.#orbit = { ...orbit };
    this.#draw();
  }

  /** Frees the view's GPU resources and its context. */
  dispose() {
    const gl = this.#gl;
    this.#release();
    gl.deleteProgram(this.#lines);
    gl.deleteProgram(this.#text);
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }

  #lineBuffers = [];
  #markBuffers = [];
  #textBuffers = [];

  #buffer(data, usage = this.#gl.STATIC_DRAW) {
    const gl = this.#gl;
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, usage);
    this.#buffers.push(buffer);
    return buffer;
  }

  #release() {
    const gl = this.#gl;
    for (const buffer of this.#buffers) {
      gl.deleteBuffer(buffer);
    }
    this.#buffers = [];
    if (this.#texture !== null) {
      gl.deleteTexture(this.#texture);
      this.#texture = null;
    }
    this.#geometry = null;
  }

  /**
   * The strings of `texts` drawn white on a transparent canvas, in rows,
   * each in a cell of its box's proportions: its width plus a tenth of its
   * ascent at each end, and from its ascent above the baseline to its
   * descent below. Returns the canvas and each text's cell as texture
   * coordinates [u0, v0, u1, v1], v0 at the top.
   */
  #atlas(texts) {
    const measuring = fontContext(document.createElement("canvas"));
    const sizes = texts.map((item) => {
      const m = measureEms(measuring, item.text);
      return { m, width: (m.width + 0.2 * m.ascent) * ATLAS_PX, height: (m.ascent + m.descent) * ATLAS_PX };
    });
    const maxSize = this.#gl.getParameter(this.#gl.MAX_TEXTURE_SIZE);
    const width = Math.min(maxSize, powerOfTwo(Math.max(ATLAS_WIDTH, ...sizes.map((s) => Math.ceil(s.width)))));
    // Shelf packing, ATLAS_GAP apart.
    let [x, y, rowHeight] = [0, 0, 0];
    const places = sizes.map((s) => {
      if (x > 0 && x + s.width > width) {
        [x, y, rowHeight] = [0, y + rowHeight + ATLAS_GAP, 0];
      }
      const place = [x, y];
      x += Math.ceil(s.width) + ATLAS_GAP;
      rowHeight = Math.max(rowHeight, Math.ceil(s.height));
      return place;
    });
    const height = Math.min(maxSize, powerOfTwo(y + rowHeight));
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const context = fontContext(canvas);
    context.fillStyle = "#ffffff";
    context.textBaseline = "alphabetic";
    const cells = texts.map((item, i) => {
      const [px, py] = places[i];
      const { m, width: w, height: h } = sizes[i];
      context.fillText(item.text, px + 0.1 * m.ascent * ATLAS_PX, py + m.ascent * ATLAS_PX);
      return [px / width, py / height, (px + w) / width, (py + h) / height];
    });
    return { canvas, cells };
  }

  #attribute(program, name, buffer, size) {
    const gl = this.#gl;
    const location = gl.getAttribLocation(program, name);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.enableVertexAttribArray(location);
    gl.vertexAttribPointer(location, size, gl.FLOAT, false, 0, 0);
    return location;
  }

  #draw() {
    const geometry = this.#geometry;
    if (geometry === null || this.#orbit === null) {
      return;
    }
    const gl = this.#gl;
    const matrix = viewMatrix(this.#orbit, geometry.center, geometry.distance, geometry.window);
    gl.viewport(0, 0, this.#canvas.width, this.#canvas.height);
    const [r, g, b] = CMAP0[0];
    gl.clearColor(r, g, b, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.disable(gl.DEPTH_TEST);

    gl.useProgram(this.#lines);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.#lines, "matrix"), false, matrix);
    for (const [[positions, colours], mode, count] of [
      [this.#lineBuffers, gl.LINES, this.#counts.lines],
      [this.#markBuffers, gl.POINTS, this.#counts.marks],
    ]) {
      if (count > 0) {
        const a = this.#attribute(this.#lines, "position", positions, 3);
        const c = this.#attribute(this.#lines, "colour", colours, 3);
        gl.drawArrays(mode, 0, count);
        gl.disableVertexAttribArray(a);
        gl.disableVertexAttribArray(c);
      }
    }

    if (this.#counts.texts > 0) {
      // Each text in the box that reads normally from the eye: spun about
      // its up vector when its normal points away from the eye, and about
      // its normal when its up direction points down the screen.
      const { eye, v } = camera(this.#orbit, geometry.center, geometry.distance);
      this.#textQuads.forEach((quad, i) => {
        const back = dot(quad.norm, sub(eye, quad.ref)) < 0 ? 1 : 0;
        const upsideDown = dot(quad.up, v) < 0 ? 2 : 0;
        this.#textPositions.set(quad.boxes[back + upsideDown], i * quad.boxes[0].length);
      });
      gl.bindBuffer(gl.ARRAY_BUFFER, this.#textBuffers[0]);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, this.#textPositions);
      gl.useProgram(this.#text);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.#text, "matrix"), false, matrix);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.#texture);
      gl.uniform1i(gl.getUniformLocation(this.#text, "atlas"), 0);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      const [positions, uvs, colours] = this.#textBuffers;
      const locations = [
        this.#attribute(this.#text, "position", positions, 3),
        this.#attribute(this.#text, "uv", uvs, 2),
        this.#attribute(this.#text, "colour", colours, 3),
      ];
      gl.drawArrays(gl.TRIANGLES, 0, this.#counts.texts);
      for (const location of locations) {
        gl.disableVertexAttribArray(location);
      }
      gl.disable(gl.BLEND);
    }
  }
}

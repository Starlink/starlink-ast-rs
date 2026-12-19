// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// A stand-in for a canvas 2-D context, which Node does not have: it records
// every call and property set in order, and measures text as a fixed font
// would, 7 px a character with an ascent of 10 px and a descent of 3 px.

/** The properties whose sets are recorded. */
const PROPERTIES = [
  "fillStyle",
  "font",
  "lineCap",
  "lineJoin",
  "lineWidth",
  "strokeStyle",
  "textAlign",
  "textBaseline",
];

/** The methods recorded, with their arguments. */
const METHODS = [
  "arc",
  "beginPath",
  "closePath",
  "fill",
  "fillRect",
  "fillText",
  "lineTo",
  "moveTo",
  "resetTransform",
  "restore",
  "rotate",
  "save",
  "scale",
  "setLineDash",
  "setTransform",
  "stroke",
  "transform",
  "translate",
];

export class FakeContext2D {
  /** Every call and property set, in order: `[name, ...arguments]`. */
  calls = [];

  constructor(width, height) {
    this.canvas = { width, height };
    const values = {};
    for (const name of PROPERTIES) {
      Object.defineProperty(this, name, {
        get: () => values[name],
        set: (value) => {
          values[name] = value;
          this.calls.push([`set ${name}`, value]);
        },
      });
    }
    for (const name of METHODS) {
      this[name] = (...args) => {
        this.calls.push([name, ...args]);
      };
    }
  }

  measureText(text) {
    this.calls.push(["measureText", text]);
    return {
      width: 7 * text.length,
      fontBoundingBoxAscent: 10,
      fontBoundingBoxDescent: 3,
    };
  }

  /** The calls of one name, each as its arguments. */
  named(name) {
    return this.calls.filter((call) => call[0] === name).map((call) => call.slice(1));
  }
}

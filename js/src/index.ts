// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

/**
 * World coordinate systems for astronomy: the Starlink AST library's Rust
 * port, compiled to WebAssembly.
 *
 * Call `init` (or `initSync`) once before anything else.
 *
 * @module
 */

import wasmInit, {
  Camera,
  FitsChan,
  FitsTable,
  Frame,
  FrameSet,
  Mapping,
  Orbit,
  Plot,
  Plot3D,
  Scene,
  SvgGrf,
  Window,
  __setErrorClass,
  initSync as wasmInitSync,
} from "./wasm/ast_js.js";
import type { InitInput } from "./wasm/ast_js.js";

// free() and [Symbol.dispose]() do nothing for an object already freed, as a
// disposer is expected to: the generated free throws on a second call, which
// the end of a `using` block reaches when its object was freed inside it.
// The hidden __freed property tells the WebAssembly side that an argument has
// been freed, so that passing one is a TypeError naming the parameter.
const freed = new WeakSet<object>();
for (const prototype of [
  Camera.prototype,
  FitsChan.prototype,
  FitsTable.prototype,
  Frame.prototype,
  FrameSet.prototype,
  Mapping.prototype,
  Orbit.prototype,
  Plot.prototype,
  Plot3D.prototype,
  Scene.prototype,
  SvgGrf.prototype,
  Window.prototype,
]) {
  Object.defineProperty(prototype, "__freed", {
    get(this: object): boolean {
      return freed.has(this);
    },
  });
  const free = prototype.free;
  const freeOnce = function (this: object): void {
    if (!freed.has(this)) {
      freed.add(this);
      free.call(this);
    }
  };
  prototype.free = freeOnce;
  prototype[Symbol.dispose] = freeOnce;
}

export { version } from "./version.js";
export {
  Camera,
  FitsChan,
  FitsTable,
  Frame,
  FrameSet,
  Mapping,
  Orbit,
  Plot,
  Plot3D,
  Scene,
  SvgGrf,
  Window,
  astVersion,
  fromNative,
  legibleScale,
  toNative,
} from "./wasm/ast_js.js";
export { CanvasGrf } from "./canvas.js";
export type { CanvasGrfOptions } from "./canvas.js";
export type {
  AutoOrbit,
  BoundingBox,
  ColumnData,
  ColumnType,
  FrameLike,
  FrameRef,
  Grf,
  Grf3D,
  GrfAttr,
  GrfCap,
  GrfPrimitive,
  InitInput,
  Justification,
  MappingLike,
  NativeOptions,
  Offset2,
  PickedAxes,
  ProjectOptions,
  Resolved,
  Split,
  SvgOptions,
  TableSource,
  TextBox,
  TextBox3D,
  Unformatted,
} from "./wasm/ast_js.js";

/** An error AST reported. */
export class AstError extends Error {
  /** The error's code as the AST documentation names it, such as `"AST__BADAT"`. */
  readonly code: string;
  /** The numeric status value of the code. */
  readonly status: number;
  /** The message, then each line of context, in the order AST reports them. */
  readonly messages: string[];

  constructor(code: string, status: number, messages: string[]) {
    super(messages.join("\n"));
    this.name = "AstError";
    this.code = code;
    this.status = status;
    this.messages = messages;
  }
}

/**
 * Loads the WebAssembly module: from beside this module when no input is
 * given, or from a URL, string, Request, Response or the module's bytes.
 */
export default async function init(input?: InitInput | Promise<InitInput>): Promise<void> {
  await (input === undefined ? wasmInit() : wasmInit({ module_or_path: input }));
  __setErrorClass(AstError);
}

/** Loads the WebAssembly module from its bytes or a compiled module, synchronously. */
export function initSync(bytes: BufferSource | WebAssembly.Module): void {
  wasmInitSync({ module: bytes });
  __setErrorClass(AstError);
}

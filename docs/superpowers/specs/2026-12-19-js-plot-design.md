# Plot and Plot3D in the JavaScript package, and the browser plotter on it

Status: draft, 2026-12-19, from a design conversation with the user; a reviewer acting as the builder has read it, and its questions are answered in the text.
Branches: one per stage, stacked, the first `u/timj/js-api-5-plot` on `u/timj/js-api-4-package`.
Related: the package's design, [`2026-12-08-javascript-api-design.md`](2026-12-08-javascript-api-design.md), whose §11 sketches this release and whose rules (§3 ownership, §6 errors, §8 naming) apply here unchanged; the browser plotter's design, [`2026-11-21-wasm-fits-plotter-design.md`](2026-11-21-wasm-fits-plotter-design.md), which this replaces in part; the Plot design, [`2026-10-30-plot-design.md`](2026-10-30-plot-design.md); the Plot3D design, [`2026-11-22-plot3d-design.md`](2026-11-22-plot3d-design.md).

## Intent

The npm package `starlink-ast` reads, writes and transforms world coordinate systems but cannot draw them.
CARTA draws its coordinate grids with the C library's `astGrid`, compiled with Emscripten, through a canvas backend of its own; the package's first release covered everything in CARTA's wrapper except that.
This release adds `Plot` and `Plot3D`, drawing through backends written in JavaScript, so CARTA's `plotGrid` becomes a few lines over the package.

The browser FITS plotter (`web/plotter/`) draws through `crates/ast-plotter-wasm`, a binding built for that page alone.
It is rebuilt on the package, as a worked example of it: the page's JavaScript calls only the package, and `ast-plotter-wasm` is deleted.
A WebGL view of the plotter's 3-D grids, turned on the GPU, ends the phase as a demonstration of the 3-D backend interface.

## Goals

- **`Plot` and `Plot3D` classes** with the FrameSet role (a Plot is a FrameSet in C and in the Rust port) and their drawing methods, named as SUN/211 names them.
- **A JavaScript backend interface for each**, `Grf` and `Grf3d`, mirroring the Rust traits method for method: any object with the methods can be drawn on.
- **Two shipped 2-D backends:** `SvgGrf`, the Rust library's SVG backend, and `CanvasGrf`, written in TypeScript over a canvas 2-D context.
- **The 3-D scene, camera and projector** the plotter uses to turn a 3-D grid, from the Rust library.
- **CARTA's acceptance check:** its `plotGrid(frameSet, x1, x2, y1, y2, width, height, paddings, options)` written over the package in the README, type-checked, and run in a Node test.
- **The plotter rebuilt on the package,** with its comparison against the C library kept, now through the package.
- **A WebGL view** of the plotter's 3-D grids.

## Non-goals

- Region classes in the package, and so `regionOutline`; Regions are a later release of the package (its spec, §11).
- Typed per-attribute properties on `Plot` (`plot.grid = true`); attributes stay by name, as on every other class.
- A backend for any graphics system other than SVG, canvas 2-D and (in the plotter page only) WebGL.
- Asynchronous backends.
- The C-ABI shim's `astGrfSet`, `astGrfPush`, `astGrfPop` and the `Grf` attribute: a Plot does not hold a backend (below).
- Hosting the plotter page anywhere.

## Anti-goals

- **Logic in the binding that belongs in the library** (the package's spec, anti-goals): the backends' adapters convert and call, and every drawing decision is the library's.
- **A Plot that draws differently through the package than through the Rust API** with the same backend: `SvgGrf` through the package gives the same bytes as `SvgGrf` in Rust.
- **Losing the plotter's comparison with C:** the page's outputs stay checked byte for byte against the C library, with the same exclusion discipline (CLAUDE.md, "Comparators and skip modes").
- **Two JavaScript objects on one AST object**, and objects consumed by a call: as in the first release, arguments are copied and results are new.
- **A specialist API that exists only because of the WebAssembly boundary**, such as batching backend calls, without a measurement that shows the need (the user's rule for the fused readout call, 2026-12-08).
- **A panic export in the published package**, such as the plotter's `__trap_for_test`.

## Background

### The Rust side

- `trait Grf` (`crates/starlink-ast/src/grf/mod.rs`) has `line`, `mark`, `text`, `text_extent`, `char_height`, `scales`, `attr`, `cap`, and the defaulted `fill_polygon`, `begin_buffer`, `end_buffer` and `flush`.
  `trait Grf3d` has `line`, `mark`, `text`, `text_extent`, `char_height`, `attr`, `cap` and the defaulted `flush`.
  Coordinates are `f32`; justification is C's two-character code (`Justification::from_code`); capabilities are `Escapes`, `MJust`, `Scales` and the port's `Unicode`, and the enum is `non_exhaustive`.
- **A Plot holds no backend.** Every drawing method takes one per call (`Draw::draw_grid(&mut self, grf: &mut dyn Grf)`), so a Plot holds how its graphics look and not where they go.
  The drawing methods are `draw_grid`, `draw_border`, `draw_grid_line`, `draw_curve`, `draw_gen_curve`, `draw_poly_curve`, `draw_mark`, `draw_text`, `set_clip_region`, `clear_clip_region` and `bounding_box` (trait `Draw`), and `draw_region_outline`; Plot3D's are `draw_grid`, `draw_border`, `draw_text` and `draw_mark` (trait `Draw3d`).
- **A Plot queries its backend in the middle of drawing:** text extents, character heights, scales, capabilities and the current style, which decide where labels go.
- `Plot::get_attribute_with_grf` answers the attributes whose defaults depend on what a grid draws (`Labelling`, `Edge`, `Gap` and the rest) through a given backend; `get_attribute` answers them through a logging backend with no output.
  Plot3D has no such method.
- `SvgGrf<W: Write>` reproduces C's `grf_log.c` SVG byte for byte; `SvgOptions` adds `erase_under_text`, `equal_aspect` and `unicode`.
- `SceneGrf3d` records what a Plot3D draws as a `Scene`; `project_scene(scene, camera, window, grf, options)` draws it onto any `Grf`; `Camera`, `Orbit`, `Window` and `legible_scale` place the view.
- Plot and Plot3D implement `Frame`, `Mapping` and `Attributes`, read and write as Native text, and are classes of `classes::class_is_a` (Plot is a FrameSet, Plot3D a Plot).
  Plot overrides `add_frame` and `remove_frame`, and Plot3D `set_current`, `clear_current`, `set_base`, `add_frame` and `remove_frame`; `frameset_mut()` bypasses those overrides.

### The binding

- `crates/ast-js/src/wasm.rs` gives each class its methods through `attribute_methods!`, `frame_methods!` and `mapping_methods!`; FrameSet's own methods are written in its `impl`.
- `JsTableSource` (around `wasm.rs:1331`) is the precedent for JavaScript called from inside a Rust call: `Function::call3`, an exception parked in an `Rc<RefCell<Option<JsValue>>>`, `AST__INTER` returned to the library, and the method rethrowing the parked value.
- A Plot or Plot3D read from a FitsChan or Native text throws today (`objects.rs`, `unsupported`).
- Plot's grid, border, curve, label and tick code is already linked into the package's module, through the attribute layer, which draws a grid through the silent logging backend to answer `get`: the module is 6.68 MB raw, 1.99 MB gzip and 1.37 MB brotli, and CI holds it under 7 MB raw.

### CARTA

CARTA's `plotGrid` (`wasm_src/ast_wrapper/ast_wrapper.cc`, read 2026-12-19) fits the image's pixel box into the canvas less paddings at equal aspect, calls `astPlot` with that graphics box in canvas pixels and its options string, and then `astBBuf`, `astGrid`, `astEBuf`.
Its backend (`grf_debug.cc`) draws on a canvas 2-D context set by `setCanvas`, with y flipped so graphics y runs up; `Colour` and `Font` are indices into JavaScript lists of CSS colours and fonts (`setColors`, `setFontList`); markers are glyphs from a list; text is measured with `measureText`; `astGBBuf` clears the canvas.
CARTA has no 3-D plotting.

### The plotter

The page reproduces the AST FITS plotter CGI page, whose server runs `fplottest.f`; `ast-plotter-wasm` follows that program's steps, and `tools/oracle_fixtures/fits_plotter_probe.c` follows them on the C library to write the fixtures `ast-plotter-wasm`'s tests compare with byte for byte.
The steps: read the header into a FitsChan with the FitsChan settings; take the plot box from `NAXIS1` and `NAXIS2` (100 when absent); read the FrameSet; write it back as FITS-WCS into the rewound FitsChan and list every card; write it as Native text; select the axes by the version character; fit the graphics box in PGPLOT's equal-aspect window in single precision; draw the grid.
`fplottest.f` reads `NAXISn` with `AST_FINDFITS` and a Fortran `READ` of the card text, written before `astGetFits<X>` was made public (7 October 2005, `fitschan.c`'s history).
A header with three axes is drawn as a Plot3D recorded into a `Scene` and projected to SVG; dragging re-projects the kept scene.
The page is one HTML file that opens from `file://`, built with wasm-bindgen's `no-modules` target and the module inlined as base64, and it draws in a Worker.

## Approaches

### Calling a JavaScript backend

The Plot's queries need answers while it draws, so any approach answers them synchronously.

- **A. One JavaScript call per backend method.**
  A Rust adapter implements `Grf` by calling the JavaScript object's method each time, as the table source does.
  It mirrors the trait exactly, so any object with the methods works; it costs one crossing per call, a few hundred for a grid (the AITOFF test grid draws about 120 primitives, plus its queries).
- **B. Record in Rust, replay in JavaScript.**
  Fast, but text could not be measured with the browser's fonts, since the queries need answers during drawing; CARTA's case rules it out.
- **C. Like A, with drawing calls buffered** and sent in batches, queries answered at once.
  Fewer crossings, harder ordering, and a saving nobody has measured.

**Picked by the user: A.**
C is the later optimization if a measurement asks for it.

### The shipped backends

- **A. Both `SvgGrf`, from Rust, and `CanvasGrf`, in TypeScript.**
  `SvgGrf` is deterministic, checked against C and needs no web page, so the plotter uses it and its comparison with C survives; `CanvasGrf` measures text with the browser's fonts, which is CARTA's case, and is the reference implementation of the JavaScript interface.
  The most code, and Node has no canvas, so `CanvasGrf` is tested against a recording stand-in for a 2-D context.
- **B. `SvgGrf` only;** CARTA ports its canvas backend onto the interface itself.
- **C. Canvas only;** the plotter loses its comparison with C.

**Picked by the user: A.**

### The WebGL demonstration

- **A. A third view of the plotter's 3-D grids,** switchable between SVG and WebGL, reusing the page's header, settings and examples, as the phase's last stage.
- **B. A separate page** with its own inputs and build.
- **C. A later phase.**

**Picked by the user: A.**

### Modules

**One module.**
Objects cannot pass between two WebAssembly instances except as text, so a separate Plot module could not draw a FrameSet the main module read.
The size is measured once Plot is linked, at the end of stage 1, and again at the end of stage 3, which links Plot3D's drawing, the scene and the projector.
If the optimized module goes over 7 MB raw, work stops there and the figures go to the user, who decides whether the budget should be on the compressed size instead; no later stage starts until then.

## Constraints

The package's constraints (its spec, "Constraints") hold; these are the ones this release leans on.

- A backend method is called from inside a Rust call, while the Plot is borrowed mutably.
  An exception it throws is caught by `js_sys::Function::call*` and returned as a value, never unwound through WebAssembly frames.
  A backend that uses the Plot being drawn gets wasm-bindgen's "recursive use of an object" error; one that uses other package objects is fine.
- A backend is synchronous: a returned Promise is not awaited.
- `wasm32-unknown-unknown` has one thread, so the adapter holding a `JsValue` needs no `Send`; `Grf` does not require `Send`, so no `unsafe impl` is needed (unlike `TableSource`).
- A panic traps the instance; the plotter replaces its Worker, as now.
- The plotter's single file opens from `file://`, and stays so (the user, 2026-12-19); ES module scripts do not load from `file://` in current browsers, and the package is an ES module of several files, so the page's build bundles them (section 7).

## Design

### 1. The backend interfaces

```ts
type Justification = string;   // C's two characters: one of M B C T, then one of L C R ("CC", "BL")
type GrfAttr = "style" | "width" | "size" | "font" | "colour";
type GrfPrimitive = "text" | "line" | "mark";
type GrfCap = "escapes" | "mjust" | "scales" | "unicode";   // more may come: answer false to any unknown

interface TextBox { x: [number, number, number, number]; y: [number, number, number, number] }

interface Grf {
  line(x: Float32Array, y: Float32Array): void;
  mark(x: Float32Array, y: Float32Array, type: number): void;
  text(text: string, x: number, y: number, just: Justification, upx: number, upy: number): void;
  textExtent(text: string, x: number, y: number, just: Justification, upx: number, upy: number): TextBox;
  charHeight(): [number, number];              // [along x, along y]
  scales(): [number, number];                  // asked only when cap("scales") is true
  attr(attr: GrfAttr, value: number | undefined, prim: GrfPrimitive): number;   // the old value; sets unless undefined
  cap(cap: GrfCap, value: number): boolean;
  fillPolygon?(x: Float32Array, y: Float32Array): void;
  beginBuffer?(): void;
  endBuffer?(): void;
  flush?(): void;
}

interface TextBox3D { x: [n, n, n, n]; y: [n, n, n, n]; z: [n, n, n, n]; baseline: [n, n, n] }   // n = number

interface Grf3D {
  line(x: Float32Array, y: Float32Array, z: Float32Array): void;
  mark(x: Float32Array, y: Float32Array, z: Float32Array, type: number, norm: [number, number, number]): void;
  text(text: string, ref: [number, number, number], just: Justification, up: [number, number, number], norm: [number, number, number]): void;
  textExtent(text: string, ref: [number, number, number], just: Justification, up: [number, number, number], norm: [number, number, number]): TextBox3D;
  charHeight(): number;
  attr(attr: GrfAttr, value: number | undefined, prim: GrfPrimitive): number;
  cap(cap: GrfCap, value: number): boolean;
  flush?(): void;
}
```

The methods, their arguments and their meaning are the Rust traits', which are C's `grf.h` and `grf3d.h`; each doc comment in the `.d.ts` says what the trait's says, including that `up` is a direction read on the page, never rescaled.
The optional methods default as the trait's do: nothing.
Points are `Float32Array`s because the traits' coordinates are `f32`; scalars are numbers, widened from `f32` exactly.
The backend's methods are called with the backend as `this`, so a class instance works.

**Checking.**
Before drawing, the adapter checks that the object has every required method and throws a `TypeError` naming the first missing one, so a typo fails before anything is drawn.
A return value of the wrong shape (a `textExtent` without four corners, a `charHeight` that is not two numbers, an `attr` that is not a number, a `cap` that is not a boolean) is a `TypeError`.

**Errors.**
An exception a backend method throws, or a `TypeError` for its return value, is parked; the adapter returns `AST__INTER` to the library, which stops drawing as it does for a Rust backend's error; the drawing method then throws the parked value, unchanged, as `FitsChan.read` does for its table source.
`cap` cannot fail in the trait, so an exception from `cap` is parked and the adapter answers `false`, and the drawing method throws it when the library returns.
The Plot is usable afterwards.

### 2. `SvgGrf`

```ts
new SvgGrf(options?: { width?: number; height?: number; eraseUnderText?: boolean; equalAspect?: boolean; unicode?: boolean });
finish(): string;    // the SVG document; the SvgGrf is spent afterwards, and any further use throws
```

It wraps the Rust `SvgGrf` over a `Vec<u8>` with `SvgOptions`' defaults for what is not given (720 by 540, the rest as the Rust defaults are).
A drawing method given an `SvgGrf` draws through the Rust backend directly, with no call into JavaScript.
Its methods are not exposed one by one: it is a backend to hand to a Plot, not an object to draw on by hand.

### 3. `CanvasGrf`

A class of the TypeScript layer implementing `Grf` over a `CanvasRenderingContext2D` or an `OffscreenCanvasRenderingContext2D`, so it draws on a page or in a Worker.

```ts
new CanvasGrf(context, options?: {
  colours?: string[];      // CSS colours, indexed by the Colour attribute; the default list is PGPLOT's first 16
  fonts?: string[];        // CSS font families, indexed by the Font attribute
  markers?: string[];      // glyphs, indexed by marker type
  fontSize?: number;       // pixels at Size 1
  lineWidth?: number;      // pixels at Width 1
  background?: string;     // the fill for fillPolygon
});
```

- **Graphics coordinates are the canvas's pixels with y running up from the bottom edge,** as CARTA's are, so a caller gives the Plot's graphics box in pixels.
  `CanvasGrf` flips y in its own arithmetic and leaves the context's transform as it found it.
- Text is measured with `measureText`, and `text` and `textExtent` use the same measurement, so labels fit what is drawn.
- It answers `scales`, `mjust` and `unicode` true and `escapes` false, so the Plot draws superscripts and the like itself through ordinary `text` calls.
- Line styles are PGPLOT's five as dash patterns.
- `fillPolygon` fills with `background`; `beginBuffer` and `endBuffer` do nothing, and clearing the canvas is the caller's.

### 4. `Plot`

```ts
new Plot(frame: FrameLike, graphbox: ArrayLike<number>, basebox: ArrayLike<number>, options?: string);   // astPlot; each box [x1, y1, x2, y2]
grid(grf: Grf | SvgGrf): void;
border(grf: Grf | SvgGrf): boolean;
gridLine(grf, axis: number, start: ArrayLike<number>, length: number): void;
curve(grf, start: ArrayLike<number>, finish: ArrayLike<number>): void;
genCurve(grf, map: MappingLike): void;
polyCurve(grf, points: Float64Array[]): void;                  // one array per axis of the current Frame
mark(grf, points: Float64Array[], type: number): void;
text(grf, text: string, pos: ArrayLike<number>, up: ArrayLike<number>, just: Justification): void;
clip(which: FrameRef, lbnd: ArrayLike<number>, ubnd: ArrayLike<number>): void;   // astClip
clearClip(): void;                                                                // astClip with AST__NOFRAME
boundingBox(): { lbnd: [number, number]; ubnd: [number, number] };
get(name: string, grf?: Grf | SvgGrf): string;
```

plus every FrameSet, Frame and Mapping method of the first release, and `set`, `test`, `has`, `clear`, `setAttr`, `getNumber`, `getBoolean`, `class`, `isA`, `copy` and `free`.

- `new Plot` takes a Frame, FrameSet, Plot or Plot3D, copied as every argument is; given a Plot3D it is a Plot of the Plot3D's Frames, as `astPlot` is in C and `Plot::new` is in Rust.
- `Plot`, `Plot3D` and `FrameSet` are unrelated classes in TypeScript, as `Frame`, `Mapping` and `FrameSet` are: wasm-bindgen exports no inheritance, and Plot3D's drawing methods take a different backend, so it could not extend `Plot` anyway.
  The relation is `isA`'s, from the library's class table.
- A Plot is accepted wherever a `FrameLike` or `MappingLike` is, and `FrameLike` and `MappingLike` gain `Plot` and `Plot3D`.
- A FitsChan read or `fromNative` of a Plot or Plot3D returns one, where it threw before.
- `class` is `"Plot"`; `isA("FrameSet")`, `isA("Frame")` and `isA("Mapping")` are true, through `classes::class_is_a`.
- **The FrameSet methods go through Plot's own overrides** (`add_frame`, `remove_frame`, and Plot3D's `set_current`, `clear_current`, `set_base`), never through `frameset_mut()`, which bypasses them; a new `frameset_methods!` macro gives FrameSet, Plot and Plot3D the methods once.
- `get(name, grf)` is `get_attribute_with_grf`: C's `astGet` on a Plot works out a grid-dependent default through the Plot's backend, and here the caller names it; without `grf` it is `get_attribute`, through the silent logging backend, whose text sizes may differ from a canvas's.
- The `grf` parameter is typed `Grf | SvgGrf`; the binding takes an `SvgGrf` by reference and draws through it directly, and adapts any other object.

`text` takes `up` and `just` after `pos`, as `astText` orders them; the escape sequences in `text` are interpreted as the Plot's `Escape` attribute says.

### 5. `Plot3D`, the scene and the camera

```ts
new Plot3D(frame: FrameLike, graphbox: ArrayLike<number>, basebox: ArrayLike<number>, options?: string);   // each box [x1, y1, z1, x2, y2, z2]
grid(grf: Grf3D | Scene): void;
border(grf: Grf3D | Scene): boolean;
text(grf, text: string, pos: ArrayLike<number>, up: ArrayLike<number>, just: Justification): void;
mark(grf, points: Float64Array[], type: number): void;
```

plus the FrameSet, Frame and Mapping methods and the attribute methods, as `Plot` has; `class` is `"Plot3D"` and `isA("Plot")` is true.
These four are Plot3D's drawing methods, as `Draw3d` has them; the 2-D ones (`gridLine`, `curve`, `clip` and the rest) are not on it, and its `get` takes no backend.

```ts
new Scene(mmPerWorld?: number);                 // SceneGrf3d: a backend that records; the scale as set_scale
scene.length: number;
scene.project(camera: Camera, window: Window, grf: Grf | SvgGrf,
              options?: { pageWidth?: number; pageHeight?: number; erase?: boolean; screenAlignedText?: boolean }): void;

Orbit.auto(lbnd: ArrayLike<number>, ubnd: ArrayLike<number>): { orbit: Orbit; window: Window; center: [number, number, number] };
orbit.azimuth, orbit.elevation, orbit.distance, orbit.perspective;    // read-only
orbit.withAzimuth(deg), withElevation(deg), withDistance(d), withPerspective(p): Orbit;   // new values, as the Rust methods
orbit.camera(center): Camera;
new Camera(eye, target, up, screen);  camera.project(point): [number, number] | null;
Window.fit(camera, lbnd, ubnd): Window | null;  window.scaled(factor): Window;  window.x1, x2, y1, y2;
legibleScale(window: Window): number;
```

A `Scene` is a backend a Plot3D draws into once; projecting it again from another camera calls nothing but the projector, so turning a view never draws the grid again.
These are the Rust types' methods under their JavaScript names, each a class wrapping the Rust value, since each carries invariants its constructor checks.

### 6. CARTA's `plotGrid`

The README carries CARTA's `plotGrid` over the package, type-checked with the other examples, roughly:

```ts
function plotGrid(fs: FrameSet, x1: number, x2: number, y1: number, y2: number,
                  width: number, height: number, pad: Paddings, options: string, grf: CanvasGrf): void {
  const nx = x2 - x1, ny = y2 - y1;
  const gx1 = pad.left, gx2 = width - pad.right, gy1 = pad.bottom, gy2 = height - pad.top;
  const scale = Math.min((gx2 - gx1) / nx, (gy2 - gy1) / ny);
  const cx = (gx1 + gx2) / 2, cy = (gy1 + gy2) / 2;
  using plot = new Plot(fs, [cx - nx * scale / 2, cy - ny * scale / 2, cx + nx * scale / 2, cy + ny * scale / 2],
                        [x1, y1, x2, y2], options);
  plot.grid(grf);
}
```

A Node test runs it through a `CanvasGrf` on a recording stand-in for a 2-D context and checks that a grid was drawn and labelled.

### 7. The plotter on the package

**The page** imports the package and does `fplottest.f`'s steps in its own JavaScript, in its Worker:

- a `FitsChan` with the FitsChan settings, the header's cards put one by one;
- the plot box `0.5, 0.5, NAXIS1 + 0.5, NAXIS2 + 0.5`, each from `getFitsI(name) ?? 100` (the user's decision, 2026-12-19), with `Card` cleared first;
- `read()`; FITS-WCS by clearing `Card`, setting `Encoding=FITS-WCS`, `write`, then every card; Native text by `toNative`;
- the version character: `$` makes the base Frame current, a letter makes current the Frame `findIdent` gives;
- the graphics box in single precision, every step rounded with `Math.fround` as the Fortran and the Rust `graphics_box` compute in `f32`, so the box is bit for bit the one C draws in;
- `new Plot`, `set` with the Plot settings, `grid` through an `SvgGrf` with the options `ast-plotter-wasm` passes today: the page's width and height, `equalAspect` and `unicode` both from its page-look switch, and `eraseUnderText` left at its default.

A `NAXISn` card whose value is not an integer makes `getFitsI` throw; that error fails every output, in AST's words, as a failed read does, with no fallback to 100.
The C probe does the same with `astGetFitsI`'s error, so the two agree, and the fixtures' `string_naxis1` case, a string `NAXIS1`, shows it.

A 3-D current Frame draws a `Plot3D` over the unit cube into a `Scene` at `legibleScale` of the automatic window, and projects it through `Orbit` and `SvgGrf` as the page does now, the letterboxing and the zoom and elevation limits in the page's JavaScript.
Each output reports its own error in AST's words, as now.

**The C probe** reads `NAXISn` with `astGetFitsI`, so it and the page read the header alike, and the fixtures are regenerated in the same commit; an example whose output changes is named in the commit message.

**The page stays one file that opens from `file://`,** with everything in it (the user, 2026-12-19).
Its Worker's source is an ES module that imports from `starlink-ast` as a consumer's code does; the build bundles it with the package's `dist/` into one classic script with esbuild, pinned exactly as a development dependency of `js/`, and inlines that script, the page's other files and the `.wasm` as base64 into the HTML, as the build inlines the glue and the module now.
The Worker is made from that script as it is now, and initializes the package with `initSync` (or `init`) on the decoded bytes, so nothing is fetched and the package's `new URL(..., import.meta.url)` default is never reached.
A hand-written script that rewrites the imports was the alternative; it would break silently when `tsc` or wasm-bindgen change the shape of their output, where a bundler is built to follow it, and bundling is what a consumer's own build does with the package anyway.

**`crates/ast-plotter-wasm` is deleted,** with `tools/build_plotter.sh`'s cargo step for it; the page's build takes the package's `dist/` from `tools/build_js.sh`.
Its comparison moves to a Node test that runs the page's bundled Worker script, the bytes the page runs, against the same C fixtures and the same per-case exclusion list with its reasons, with a companion test that fails when an excluded case starts matching.
The comparison draws at 600 by 600 pixels with the page-look switch off, as `test_plotter.rs` does now.
The cube's SVG, which C cannot draw, is compared with a fixture the Rust library writes natively and a Rust test holds to the library, as `js/test/expected/` is.
The smoke test's trap check goes, since no build of the package may export a panic; in its place a test has the Worker reply with an internal error, as a trapped instance makes it reply, and checks that the page replaces the Worker and draws again.

**CI:** the `plotter-wasm` job and the `js` job's plotter smoke step go with the crate; the `js` job builds the page from the package it has just built and runs the page's Node tests on Node 24 and 26 with the package's.

### 8. The WebGL view

For a 3-D grid the page offers SVG or WebGL.
In WebGL the Worker draws the Plot3D once through a `Grf3D` written in the page's JavaScript, which collects polylines, markers and text into arrays sent to the main thread.
Its text measurement is a function it is given: the page gives one over an offscreen canvas's `measureText`, scaled so that a character is as high in world units as `SceneGrf3d`'s at `legibleScale` of the automatic window, the scale the SVG view records at, so labels are the same size in both views.
The main thread draws them with WebGL and turns the view on the GPU with no message to the Worker; text is drawn from a texture of the measured strings.
Browsers draw WebGL lines one pixel wide whatever width is asked, so wider lines need triangles; whether to draw them is the builder's.
The view is checked by eye.
The Node tests give the page's `Grf3D` a measuring function that measures as `LogGrf3d`'s character model does, draw a Plot3D grid through it, and compare what it collected with what `LogGrf3d` logs for the same grid, so the page's geometry is checked with the text laid out alike on both sides.

### 9. Testing

- **Native tests** of the adapters' plain-Rust parts (`cargo test -p ast-js`): justification and attribute names both ways, the shape checks of returned values.
- **Node tests:**
  - a grid drawn through `SvgGrf` equals the SVG the Rust library writes natively for the same FrameSet, box and settings, bit for bit, with the expected file in `js/test/expected/` written and held by a Rust test as the first release's are;
  - a grid drawn through a JavaScript `Grf` that writes `grf_log.c`'s log lines equals `LogGrf`'s log of the same grid, so every method's arguments and return values cross correctly;
  - the same for `Grf3D` through `LogGrf3d`;
  - a backend that throws from each method, after which the drawing method has thrown that value and the Plot draws again; a backend that calls the Plot being drawn; a missing method; a wrong return shape; `cap` throwing;
  - `get(name, grf)` against `get(name)` on an attribute whose default depends on text size;
  - every Plot and Plot3D method that takes an object, then the argument used and freed (the first release's ownership tests);
  - `isA`, `class`, a Plot through `fromNative` and back through `toNative`, a Plot passed as a `FrameLike`;
  - `CanvasGrf` on a recording stand-in for a 2-D context, and CARTA's `plotGrid`;
  - the plotter's comparison with C (section 7).
- **The README's examples** type-check with TypeScript 6.0 and the current release, as now.
- **Size:** `--check-size` as now; the figures before and after Plot go in this document's "As built".

### 10. Stages

One stacked branch each, in this order; each leaves the tree passing its tests.

1. **`u/timj/js-api-5-plot`:** `Plot`, the `Grf` interface and adapter, `SvgGrf`, the `frameset_methods!` macro, reads that return a Plot; the size measured.
2. **`u/timj/js-api-6-canvas`:** `CanvasGrf`, CARTA's `plotGrid` in the README and its test.
3. **`u/timj/js-api-7-plot3d`:** `Plot3D`, the `Grf3D` interface and adapter, `Scene`, `Orbit`, `Camera`, `Window`, `legibleScale`.
4. **`u/timj/js-api-8-plotter`:** the plotter on the package, the C probe on `astGetFitsI`, the comparison in Node, `ast-plotter-wasm` deleted, CI updated.
5. **`u/timj/js-api-9-webgl`:** the WebGL view.

The package's spec gets a pointer from §11 to this document; the plotter's spec gets a status line saying the page is built on the package and `ast-plotter-wasm` is gone.

## Decided by the user

- Plot and Plot3D join the package, drawing through JavaScript implementations of `Grf` and `Grf3d`; the plotter is rebuilt on the package; CARTA's `plotGrid` in a few lines is the acceptance check (the brief, 2026-12-19).
- The plotter is a worked example of the package, and reads `NAXISn` with `getFitsI` (2026-12-19).
- The package ships `SvgGrf` from Rust and a canvas backend in TypeScript (2026-12-19).
- A WebGL view of 3-D grids, in the plotter, as the last stage of this phase (2026-12-19).
- A JavaScript backend is called once per backend method (2026-12-19).
- The plotter stays one HTML file that opens without a server, with everything bundled into it (2026-12-19).
- One stacked branch per stage, the first `u/timj/js-api-5-plot`; fixups with `git commit --fixup`; the user pushes.

## Calls made by Claude, not yet reviewed by the user

- One module, with the size measured after stage 1 and taken to the user if over 7 MB raw.
- The interface's names: `textExtent`, `charHeight`, `fillPolygon`, `beginBuffer`; attributes, primitives and capabilities as lower-case strings; justification as C's two-character code; points as `Float32Array`.
- An exception from `cap` is thrown after drawing, the adapter answering `false` meanwhile.
- `SvgGrf` exposes `finish` and its options only.
- `CanvasGrf`'s coordinates are canvas pixels with y up, as CARTA's are, flipped in its arithmetic rather than in the context.
- `clearClip()` for `astClip` with `AST__NOFRAME`.
- `get(name, grf?)` on Plot; Plot3D's `get` has no `grf`, since the library has no route for it.
- The scene and camera types are classes, not plain objects.
- The page's Worker is bundled with esbuild, pinned as a development dependency of `js/`, rather than by a script that rewrites imports; the Node comparison runs the bundle.
- The plotter's graphics box uses `Math.fround` at each step.
- The C probe moves to `astGetFitsI`; a malformed `NAXISn` fails every output, in the page and the probe alike, with a fixture for it.
- The page keeps `ast-plotter-wasm`'s `SvgGrf` options, and the comparison its 600 by 600 size with the page look off.
- The trap check is replaced by a stand-in Worker that replies with an internal error.
- The plotter's CI moves into the `js` job.
- `Plot`, `Plot3D` and `FrameSet` are unrelated TypeScript classes; `new Plot(plot3d)` is allowed, as in C.
- A size over budget stops work at the stage that measured it.
- The WebGL view's backend is written in the page, measuring text through a function it is given: an offscreen canvas in the page, `LogGrf3d`'s character model in the tests.
- Five stages in the order of section 10.

## Left to the builder

- `CanvasGrf`'s default font size, line width and marker glyphs, and how it sizes text with `Size` and handles `devicePixelRatio`.
- The adapter's Rust shape, provided it parks exceptions as the table source does.
- The expected-file layout for the new Node tests.
- Whether WebGL draws wide lines as triangles, and how text is laid in its texture.
- Whether the page's build becomes part of `tools/build_js.sh` or stays its own script.

## As built

### Stage 1: `u/timj/js-api-5-plot`

- **Size.** With Plot, `SvgGrf` and the backend adapter linked, the module after `wasm-opt -Oz` (binaryen 134) is 6.85 MB raw (6,851,520 bytes), 2.04 MB gzip and 1.40 MB brotli, against 6.68, 1.99 and 1.37 MB before; gzip at level 9 and brotli at quality 11, from Node's `zlib`.
  That leaves 0.15 MB of the 7 MB budget for stage 3.
- **The library gained two methods** so that a Plot3D keeps its plots in step as C's do: `Plot3D::add_frameset` and `Plot3D::remap_frame` run C's `UpdatePlots`, as C's `astAddFrame` and `astRemapFrame` reach it through `astSetCurrent`; both are probed against C.
- **A Plot's own transform normalizes its outputs and a Mapping holding it does not**, in C too: `Mapping.series(plot, m)` transforms as `plot.mapping("base", "current")` does, not as `plot.tranPoint`.
- **A text box of NaN corners does not stop a grid:** the library draws on, so a backend's degenerate metrics show in the drawing rather than as an error.
- **No default of the AITOFF test header depends on the backend:** `get("Gap(1)", grf)` asks the backend `cap("scales")` and `scales()` and answers as `get` does; the test pins those calls.
- **An argument of the wrong class** is named as "a Frame, FrameSet or Plot" (and "a Mapping, FrameSet or Plot", "a Frame, Mapping, FrameSet or Plot"); Plot3D joins them in stage 3.

### Stage 3: `u/timj/js-api-7-plot3d`

- **Size.** With Plot3D, the `Grf3D` adapter, the scene, the projector and the camera linked, the module after `wasm-opt -Oz` (binaryen 134) is 6.96 MB raw (6,961,110 bytes), 2.07 MB gzip and 1.42 MB brotli, measured as in stage 1: 39 KB under the 7 MB budget.
  The later stages add JavaScript to the page, not code to the module, but anything more the package takes in needs the budget decided first.
- **`new Plot(plot3d)` throws `AST__NAXIN`,** where section 4 says it is allowed, as in C: C's `astInitPlot` takes a Plot's Frames but requires the base Frame to be 2-D, and a Plot3D's base Frame is its 3-D graphics Frame, so C refuses it too.
  The binding accepts a Plot3D as a `FrameLike`, and the library gives C's error.
- **A 2-D backend handed to a Plot3D** has the 3-D interface's method names, so it passes the check before drawing and is stopped by the first answer of the wrong shape, a `TypeError` naming `charHeight`.
- **A Scene drawn into while it is projected,** by a JavaScript backend of the projection, throws an `Error` naming the Scene rather than trapping the module.
- **Camera, Window and Orbit hold `f32` values,** as the Rust types do: `orbit.withAzimuth(a).azimuth` is `Math.fround(a)`.

### Stage 4: `u/timj/js-api-8-plotter`

- **`NAXISn` through `astGetFitsI`** changes only `string_naxis1`'s outputs: its error is now `astGetFitsI`'s, where it was the later failure of the read in `astGetFitsF`.
  No example's outputs change.
- **`cobe.svg` keeps its capture.** Rerun on macOS at the pin `f0b825e2` (2026-12-11), the probe draws `cobe.svg` differently from the fixture, with the old probe as with the new, while the port matches the fixture.
  The fixture is a Linux capture at `51123135`, and C breaks `cobe`'s label ties differently on macOS and on Linux (`PLAN.md` §6), so the rerun cannot tell a platform difference from a change at the pin.
  Whether the pin changed it is settled by a capture on Linux at `f0b825e2`; a capture on macOS would break the comparison CI runs on Linux.
- **The page is 12.35 MB** (12,347,278 bytes; 3.58 MB gzip, 2.32 MB brotli), nearly all of it the package's 6.96 MB module as base64; the Worker's bundled script is 211 KB.
  The script goes into the page as a JSON string with every `<` escaped, so nothing in it can end or change the script element, and the page makes its Worker from that text.
- **`tools/build_plotter.sh --reuse-package`** builds the page on `js/dist` as `tools/build_js.sh` left it, so CI builds the page from the package its previous step built rather than building the package twice.
  CI's smoke step became the page's build and tests in the commit that removed the smoke test; the `plotter-wasm` job goes with the crate.
- **The page's own messages format numbers as JavaScript does:** an absurd size of infinity reads `Infinity` where the Rust plotter wrote `inf`, and `-0` reads `0`; every size the tests give reads as before.
- **The comparison keeps every test of `test_plotter.rs`,** and takes two checks from the deleted smoke test: a date axis, whose tick spacing reads the clock, and two requests in flight answered each with its own id.
- **Checked in a browser:** headless Chrome opening the page from `file://` draws all nine examples, shows the camera controls for the cube, and draws the cube again when it is dragged.

### Stage 5: `u/timj/js-api-9-webgl`

- **`CollectingGrf3D` measures in character heights.**
  Its measuring function gives a text's width, ascent and descent in character heights, and it takes the character height in mm at a text size of 1 and the scale in mm per world unit, so its boxes follow `model3d.rs`'s single-precision arithmetic in its order, with world units per character height in place of the scale.
  With `LogGrf3d`'s character model of 4 mm every value differs from `LogGrf3d`'s by a power of two, so the boxes and the character height are `LogGrf3d`'s to the bit at every text size and scale, as `text3d.json` checks; the page measures in ems of the browser's sans-serif font.
- **Each collected text carries four boxes.**
  The library's 3-D backends flip a text the camera sees from behind or upside down at drawing time (C's `getTextAxes` in `grf3d_pgplot.c` and `FlipTextAxes` in `grf3d_log.c`, `project.rs` in the port), so the Worker lays out the text's own box and the three flipped ones, and the WebGL view picks one per text as it turns.
  Without them, labels on the faces turned away from the automatic camera read mirrored.
- **A text justified at its bottom is drawn on its baseline.**
  The box `model3d.rs` measures text with has no bottom and centres an `M` text (C's `TextBox` in `grf3d_log.c`), which put the Plot3D's `MC` axis labels over their tick labels in WebGL.
  The drawn boxes take `M` as the baseline, as the projector draws it (C's `SvgText`), and `textExtent` keeps the library's box; C's PGPLOT backend puts the bottom, below the descenders, at the reference point.
- **The Worker keeps the `Plot3D`** with the recorded scene, and draws it again for a `webgl` request; the reply transfers its arrays and adds the automatic window, the cube's center and the orbit's distance, from which the view builds the SVG view's camera on the GPU.
- **`webgl.js` is bundled as the global `PlotterWebGL`,** so `plotter.js` stays a classic script that the page test runs with a stand-in view.
- **Text is drawn from a mipmapped texture read one level sharper than the filter picks,** and the canvas is opaque: without either, the small labels of the automatic view showed dim.
  Lines are one device pixel wide; wide lines as triangles were not built.
- **The page is 12.38 MB** (12,376,875 bytes); the WebGL view's bundle is 15 KB.
- **Checked in headless Chrome** with software WebGL: at the automatic orbit and after a drag, the WebGL view shows the cube's lines where the SVG view does, with every label reading left to right.
  Safari and Firefox are not checked.

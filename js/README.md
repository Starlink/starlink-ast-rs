# starlink-ast

World coordinate systems for astronomical data in JavaScript and TypeScript: the [Starlink AST library](https://starlink.eao.hawaii.edu/starlink/AST), compiled to WebAssembly from its Rust port.

The package reads the WCS of a FITS header or of AST's Native text, transforms pixel positions to celestial, spectral and time coordinates and back, formats them for display, and builds and combines coordinate systems of its own.
Its functions are those of the C library, documented in [SUN/211](https://www.starlink.ac.uk/docs/sun211.htx/sun211.html), with the `ast` prefix removed and the first letter lowered: `astFindFits` is `findFits` and `astPurgeWCS` is `purgeWCS`.
Attribute names, their values and the library's error codes are C's too, so SUN/211's attribute reference applies unchanged.
Axis numbers and Frame indices count from 1, as in SUN/211.

The package is built from the source of the `starlink-ast` Rust crate in this repository, which was at crate version 0.2.0 when this release was made.
That source may be ahead of the crate published as that version: the package has every change made to the library up to its own release.
`astVersion()` gives the version of AST that the crate ports.

It runs in Node 24 and newer, and in browsers whose WebAssembly has the features rustc's WebAssembly target uses, bulk memory, multi-value, mutable globals, non-trapping float-to-int conversion, reference types and sign extension: Chrome 96, Firefox 79 and Safari 15, or newer ([webassembly.org/features](https://webassembly.org/features/)).
Its type definitions need TypeScript 6.0 or newer.

## Loading

The package is an ES module whose default export loads the WebAssembly module.
Every other call throws until it has.

```ts
import init, { initSync, version, astVersion } from "starlink-ast";
declare const wasmUrl: URL;
declare const wasmBytes: ArrayBuffer;

await init(); // in a browser: the package's own .wasm file
await init(wasmUrl); // or a URL, a string, a Request or a Response
await init(wasmBytes); // or the module's bytes
initSync(wasmBytes); // or synchronously, from the bytes
console.log(version, astVersion()); // the package's version, and AST's
```

Bundlers that understand `new URL(..., import.meta.url)` (webpack 5, Vite, Rollup) pick the `.wasm` file up as an asset; a page that serves it from elsewhere passes its URL.
Node's `fetch` cannot read a file, so `init()` with no argument fails there; the package exports the file as `starlink-ast/wasm`, and Node passes its bytes:

```ts
import init from "starlink-ast";
import { readFile } from "node:fs/promises";

await init(await readFile(new URL(import.meta.resolve("starlink-ast/wasm"))));
```

There is one instance per JavaScript realm: a Worker loads its own and receives objects as Native text (see [Native text](#native-text)).

## A readout

A header read, and the position under the pointer formatted for display:

```ts
import { FitsChan, FrameSet } from "starlink-ast";
declare const header: string; // the header's 80-character cards, concatenated

const chan = new FitsChan();
chan.putCards(header);
const wcs = chan.read();
if (!(wcs instanceof FrameSet)) {
  throw new Error("the header has no WCS");
}

// One point in and one out, reused on every mouse move.
const pixel = new Float64Array(2);
const world = new Float64Array(wcs.nout);
const readout = (x: number, y: number): string[] => {
  pixel[0] = x;
  pixel[1] = y;
  wcs.tranPoint(pixel, true, world);
  return wcs.formatPoint(world); // one string per axis, such as ["10:00:30.0", "2:12:00"]
};
readout(512, 512);
```

The FrameSet's base Frame is FITS's pixel grid, `GRID`, in which the centre of the first pixel is at (1, 1).
`formatPoint` formats every axis in one call, and gives each its own string so that a display can place them apart.

## Objects

There are five classes: `FitsChan`, `FitsTable`, `Frame`, `Mapping` and `FrameSet`.
A `Frame` or `Mapping` stands for any class of Frame or Mapping: `frame.class` is its AST class name, such as `"SkyFrame"`, and `Frame.sky()` returns a `Frame` with every SkyFrame attribute.
`obj.isA(className)` is true when the object is of that class or one derived from it, so `isA("SpecFrame")` is true of a DSBSpecFrame and nobody need know the hierarchy; a name that is no AST class throws a `RangeError`.

`isA` differs from C in one way: **a Frame is not a Mapping here**.
`isA("Mapping")` is false of a Frame, where C's `astIsAMapping` is true of one, and true of a FrameSet, which is both, as in C.
So whatever `isA("Mapping")` is true of has the Mapping methods.
On a FrameSet, `class` and `isA` describe the FrameSet: `class` is `"FrameSet"`, and `isA("SkyFrame")` is false whatever its current Frame; `frameAttr(which, "Class")` and `frameIsA(which, className)` describe its Frames.

A FrameSet has every Frame method, applied to its current Frame, and every Mapping method, applied to the Mapping from its base Frame to its current Frame.
Parameters that take either are typed `FrameLike` (`Frame | FrameSet`) and `MappingLike` (`Mapping | FrameSet`).

Every object belongs to the JavaScript object that holds it, and nothing is shared:

- A method that returns an object returns a new one: `frameSet.frame(i)` is a copy of the Frame, and `mapping.simplify()` and `frameSet.mapping(from, to)` are new Mappings.
  This differs from C, where `astGetFrame` returns the FrameSet's own Frame.
- An object passed to a method or a constructor is copied, and the copy is what the callee keeps: the caller's object is unchanged, still usable and still the caller's to free.
  That holds for `addFrame`, `remapFrame`, `Mapping.series`, `Mapping.parallel`, `Frame.compound`, `Frame.flux`, `Frame.specFlux`, `new FrameSet`, `putTable`, `putTables`, `write`, `convert`, `findFrame` and `toNative`, and for the table a table source returns.
  One object may be passed twice to one call, as in `Mapping.series(m, m)`.
  An object may not be passed to a method of its own, as in `frameSet.convert(frameSet)`, which throws wasm-bindgen's "recursive use of an object" `Error` because the object is in use for the call; pass `frameSet.copy()` instead.
- `copy()` is a deep copy.

## Attributes

`Frame`, `Mapping`, `FrameSet` and `FitsChan` set and read attributes by name, with C's names, syntax and values:

- `set(settings)` takes C's settings string, `"System=ICRS, Epoch=2020.0, Label(1)=RA"`, and `setAttr(name, value)` one value, a string, a number or a boolean, which may contain a comma.
  An empty string is stored as one space, as in C.
- `get(name)` gives the attribute's text, `test(name)` whether it has been set, and `clear(names)` clears a comma-separated list.
- `getNumber(name)` is the number `get` gives, so it carries the 15 significant digits AST formats an attribute with, and is `NaN` when the text is not a number or is blank; `getBoolean(name)` is whether `get` gives `"1"`.
- `has(name)` is whether `get(name)` would give a value: it is false, and never throws, for a name the object lacks (`Equinox` on a basic Frame) or a misspelled one.

Constructors take a settings string too: `Frame.sky("System=Galactic")`.
Per-axis names such as `Label(2)` and `System(1)` reach the Frame that holds the axis in a CmpFrame, as in C.
On a FrameSet, `set` changes the current Frame and keeps the FrameSet's Mappings consistent with it, as `astSet` does.
`FitsTable` has no attribute methods in this release; its `nrow`, `ncolumn` and `columnNames()` give what a caller reads.

## Transforms and bad values

```
tran(inputs: Float64Array[], forward = true, outputs?: Float64Array[]): Float64Array[]
tranPoint(point: ArrayLike<number>, forward = true, out?: Float64Array): number[] | Float64Array
```

`tran` takes one `Float64Array` per axis, all of one length: `nin` of them forward and `nout` inverse.
It returns the other count, in `outputs` when they are given, which are filled and returned so that a loop that draws allocates nothing.
`tranPoint` does the same for one point, filling and returning `out` when it is given.
An output array may also be an input array.
A count or a length that does not match throws a `RangeError`.

**A bad value is `NaN`, in and out.**
A point that cannot be transformed comes back as `NaN`, never as an exception or as AST's bad value, so a transform loop needs no `try`.
No other value is changed.

A Mapping's input and output counts can differ.
`Mapping.perm(inperm, outperm, constants)` has C's rules: `inperm` has an entry per input and `outperm` one per output, a positive entry names an axis, `-i` takes `constants[i - 1]`, and 0 gives `NaN`.
So `Mapping.perm([1, 2], [1, 2, -1], [z])` takes `(x, y)` to `(x, y, z)` and back.
An integral-field image's header gives the same shape, two pixel axes and three world axes, so `formatPoint` of its pixel position gives three strings.

## Cubes

A cube's celestial axes are found with `has` and then `getBoolean`, because `IsLonAxis(i)` and `IsLatAxis(i)` are an error, not false, on an axis that is not celestial:

```ts
import { FitsChan, FrameSet } from "starlink-ast";
declare const cubeHeader: string[]; // one card per element

const chan = new FitsChan();
chan.putCards(cubeHeader);
const cube = chan.read();
if (!(cube instanceof FrameSet)) {
  throw new Error("the header has no WCS");
}
let lonAxis = 0;
let latAxis = 0;
for (let i = 1; i <= cube.naxes; i++) {
  if (cube.has(`IsLonAxis(${i})`) && cube.getBoolean(`IsLonAxis(${i})`)) {
    lonAxis = i;
  } else if (cube.has(`IsLatAxis(${i})`) && cube.getBoolean(`IsLatAxis(${i})`)) {
    latAxis = i;
  }
}
const specAxis = [1, 2, 3].find((i) => i !== lonAxis && i !== latAxis);
```

The celestial FrameSet of an image plane comes first from `mapSplit`, which finds the Mapping from the celestial pixel axes when the sky depends on them alone.
When it depends on the spectral pixel axis too, `mapSplit` returns `null`, and the plane at one spectral pixel is taken instead, with a PermMap that fixes that pixel axis:

```ts
import { Frame, FrameSet, Mapping } from "starlink-ast";
declare const cube: FrameSet; // read as above, the sky on pixel axes 1 and 2
declare const lonAxis: number;
declare const latAxis: number;

let map: Mapping;
let sky: Frame;
const split = cube.mapSplit([1, 2]);
if (split !== null && split.outAxes.length === 2) {
  // The sky depends on pixel axes 1 and 2 alone.
  map = split.map;
  sky = cube.pickAxes(split.outAxes).frame;
} else {
  // Fix pixel axis 3 at the plane shown, z, and keep the celestial axes.
  const z = 1;
  const picked = cube.pickAxes([lonAxis, latAxis]);
  const plane = Mapping.perm([1, 2], [1, 2, -1], [z]);
  map = Mapping.series(Mapping.series(plane, cube), picked.map);
  sky = picked.frame;
}
const image = new FrameSet(cube.frame("base").pickAxes([1, 2]).frame);
image.addFrame("base", map, sky);
image.formatPoint(image.tranPoint([10, 20]));
```

The spectral axis is shown in another system or unit by setting its attributes; the FrameSet changes its Mapping to match:

```ts
import { FrameSet } from "starlink-ast";
declare const cube: FrameSet;
declare const specAxis: number;

// Frequency to wavelength in micrometers ("um" in AST's units).
cube.set(`System(${specAxis})=WAVE, Unit(${specAxis})=um`);
```

## FrameSets and alternate descriptions

A FitsChan read gives the header's primary description and its alternates as Frames of one FrameSet, with `Ident` `" "` for the primary and `"A"`, `"B"` and so on for the alternates.
`frameAttr(which, name)` reads an attribute of any Frame without copying it or changing the current Frame, so it lists the descriptions a header offers:

```ts
import { FrameSet } from "starlink-ast";
declare const wcs: FrameSet; // read from a header with alternate descriptions

for (let i = 1; i <= wcs.nframe; i++) {
  const [ident, domain, system, title] = ["Ident", "Domain", "System", "Title"].map((name) =>
    wcs.frameAttr(i, name),
  );
  console.log(i, ident, domain, system, title);
}
```

`findIdent` selects one:

```ts
import { FrameSet } from "starlink-ast";
declare const wcs: FrameSet;

const alternate = wcs.findIdent("A");
if (alternate !== null) {
  wcs.current = alternate;
}
```

A Frame is named by its index, from 1 to `nframe`, or by `"base"` or `"current"`; any other value throws a `RangeError`.
`setFrameAttr(which, settings)` changes a Frame that is not current as `set` would if it were, and restores the current Frame afterwards, even when a setting throws.

`invert()` changes the object it is called on, where `simplify()` and `mapping()` return new ones.
On a FrameSet it swaps the base and current Frames, so **inverting a shared FrameSet inverts it for everything that uses it**.
To go the other way without changing it:

```ts
import { FrameSet } from "starlink-ast";
declare const wcs: FrameSet; // shared, perhaps from a cache
declare const skyPositions: Float64Array[]; // one array per sky axis

const pixels = wcs.tran(skyPositions, false); // the inverse transform
const toPixels = wcs.mapping("current", "base"); // a new Mapping, sky to pixels
```

`convert` and `findFrame` called on a FrameSet may change its base and current Frames, as `astConvert` and `astFindFrame` do.
The FrameSet passed to them as `to` or `template` is copied, so it is not changed, where in C it would be.

## Fluxes

`Frame.flux(specVal, specFrame, options)` is a FluxFrame, a Frame for a flux density or surface brightness.
`convert` between two of them gives the conversion between their systems and units.
A flux per unit wavelength becomes one per unit frequency only at a known spectral position, which is `specVal`, in the system and units of `specFrame`:

```ts
import { Frame } from "starlink-ast";

using spectrum = Frame.spec("System=FREQ,Unit=Hz");
using from = Frame.flux(5.99584916e14, spectrum, "System=FLXDNW,Unit=erg/s/cm**2/Angstrom");
using to = Frame.flux(5.99584916e14, spectrum, "System=FLXDN,Unit=Jy");
using conversion = from.convert(to);
if (conversion === null) {
  throw new Error("no conversion between these fluxes");
}
const [jansky] = conversion.tranPoint([1e-17]); // 8.339e-6 Jy at 5000 Angstrom
```

`System` is `FLXDN` (a flux density per unit frequency), `FLXDNW` (per unit wavelength), `SFCBR` or `SFCBRW` (the same as surface brightnesses, per unit solid angle).
Between units of one system, such as Jy and mJy, no spectral position is needed: `Frame.flux(null, null, "Unit=Jy")`.

For a spectrum, whose every point has its own spectral position, `Frame.specFlux(spec, flux, options?)` joins a SpecFrame and a FluxFrame into a SpecFluxFrame, whose `convert` converts each flux at the position beside it.

## FITS headers and tables

`new FitsChan(options)` holds a header's cards: `putCards` takes them as one string of 80-character cards or as an array of cards, and `cards()` gives every card back.
`read()` gives the WCS the header describes, or `null` when there is none, and `write(obj)` writes one, giving the number of objects written, 0 when the encoding cannot describe it.
The card getters, `getFitsS`, `getFitsF`, `getFitsI`, `getFitsK`, `getFitsL`, `getFitsCF` and `getFitsCN`, give `null` for a card that is missing or has no value.
`getFitsK` and `setFitsK` carry 64-bit integers as `bigint`.

`warnings()` gives the warnings of the most recent `read` or `write`, in order.
A FitsChan reports them only while its `ReportLevel` is at least 1, its default.

A header whose axes have `-TAB` in their type looks up their coordinates in FITS binary tables.
**`TabOK` must be positive for those axes to be read**, as in C.
The tables are given up front, with `putTable(table, extname)` or `putTables({ extname: table })`, or on demand, by a table source that `read()` calls with each extension's name, version and level:

```ts
import { FitsChan, FitsTable } from "starlink-ast";
declare const tabHeader: string[];
declare const wavelengths: Float64Array; // the WCS-TAB extension's COORDS1 column

// One coordinate, at wavelengths.length points.
const table = new FitsTable();
table.addColumn("COORDS1", "double", [1, wavelengths.length], "nm");
table.putColumnData("COORDS1", wavelengths);

const chan = new FitsChan("TabOK=1");
chan.putCards(tabHeader);
chan.setTableSource((extname) => (extname === "WCS-TAB" ? table : null));
const wcs = chan.read();
```

The table source runs inside `read()`, which has three consequences:

- **It is synchronous.** The tables must already be in memory: a returned Promise is not awaited, and is a `TypeError`, as is any result other than a `FitsTable`, `null` or `undefined`.
- **It may throw.** `read()` then throws the same value, and the FitsChan is usable afterwards.
- **It must not use the FitsChan being read.** Any call on that FitsChan from inside the source throws, and unless the source catches it, `read()` throws it; the FitsChan is usable afterwards.

A `FitsTable` holds columns of `"byte"`, `"short"`, `"int"`, `"long"`, `"float"`, `"double"` or `"string"` values, put and got as `Uint8Array`, `Int16Array`, `Int32Array`, `BigInt64Array`, `Float32Array`, `Float64Array` and `string[]`; a null float or double reads as `NaN`.
A FITS string ends at its first NUL character, so a string holding one is a `RangeError`.

## Drawing

A `Plot` is a FrameSet that draws: coordinate grids with their tick marks, labels and title, the border of the valid region, curves, markers and text, each in the coordinates of its current Frame.
`new Plot(frame, graphbox, basebox, options)` copies `frame`, a Frame, FrameSet or Plot, and draws in `graphbox`, `[x1, y1, x2, y2]` in graphics coordinates, onto which the box `basebox` of `frame`'s base Frame maps; for a header's FrameSet, `basebox` is in pixels.
The new Plot's base Frame is the graphics coordinates, and the FrameSet's Frames follow it.

Each drawing method, `grid`, `border`, `gridLine`, `curve`, `genCurve`, `polyCurve`, `mark` and `text`, takes the backend to draw through as its first argument.
`SvgGrf` draws an SVG document, in which graphics coordinates 0 to 1 span the image, and `finish()` returns it:

```ts
import { FitsChan, FrameSet, Plot, SvgGrf } from "starlink-ast";
import { writeFile } from "node:fs/promises";
declare const header: string;

const chan = new FitsChan();
chan.putCards(header);
const wcs = chan.read();
if (!(wcs instanceof FrameSet)) {
  throw new Error("the header has no WCS");
}
const plot = new Plot(wcs, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 1024.5, 1024.5], "Grid=1,Colour(grid)=2");
const svg = new SvgGrf({ width: 600, height: 600 });
plot.grid(svg);
await writeFile("grid.svg", svg.finish()); // svg is spent: using it again throws
```

`SvgGrf` rounds positions to whole pixels, as the C library's logging backend does; with the option `subpixel` it places them to a hundredth of a pixel, so curves and slanted lines are drawn smooth.

Any object with the methods of the `Grf` interface is a backend too, called with the object as `this`: `line(x, y)`, `mark(x, y, type)`, `text(text, x, y, just, upx, upy)`, `textExtent(...)`, `charHeight()`, `scales()`, `attr(attr, value, prim)` and `cap(cap, value)`, and, if it has them, `fillPolygon`, `beginBuffer`, `endBuffer` and `flush`.
Positions are graphics coordinates in `Float32Array`s, and the TypeScript declarations document each method.
Three rules hold for a backend:

- **It is synchronous.** A Promise it returns is not awaited.
- **It may throw.** The drawing method stops and throws the same value, and the Plot draws again afterwards.
- **It does not use the Plot being drawn**, which is borrowed while it draws: a call on it throws `Error: recursive use of an object detected`. Other objects of the package are free to use.

`clip(which, lbnd, ubnd)` clips what is drawn to a box in one of the Plot's Frames, `clearClip()` removes it, and `boundingBox()` gives the box, `{ lbnd, ubnd }` in graphics coordinates, that the last drawing method drew in.
Some attributes' defaults, such as `Gap(1)`, depend on how the grid is drawn: `get(name, grf)` works them out through the backend that will draw it, and `get(name)` through a backend that draws nothing.

## A grid on a canvas

`CanvasGrf` draws on a canvas 2-D context, on a page or in a Worker, in the canvas's pixels with y running up from the bottom edge, and measures text with the context's fonts.
With the option `unitSquare`, graphics coordinates run from 0 to 1 across the canvas each way instead, as an `SvgGrf`'s run across its image.
The two axes still have equal scales, so on a canvas that is not square a Plot turns text along a sloping line as if the canvas were square, as on an `SvgGrf`; a graphics box in pixels turns it along the line as drawn.
`Colour`, `Font` and marker types index lists of CSS colours, CSS font families and glyphs, given as options and PGPLOT's by default; `fontSize` and `lineWidth` are the pixels at `Size` and `Width` 1, which a canvas sized in device pixels wants multiplied by `devicePixelRatio`.

This is CARTA's grid, the image's pixels `x1` to `x2` and `y1` to `y2` fitted at equal aspect inside the canvas less paddings:

```ts
import { CanvasGrf, FrameSet, Plot } from "starlink-ast";
declare const image: FrameSet; // the image's WCS, read from its header
declare const context: CanvasRenderingContext2D;

/** The canvas pixels kept clear on each side of the grid, for its labels. */
interface Paddings {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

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

const { width, height } = context.canvas;
context.clearRect(0, 0, width, height);
plotGrid(image, 0.5, 1024.5, 0.5, 1024.5, width, height,
         { left: 70, right: 20, top: 40, bottom: 50 }, "Grid=1,Colour(grid)=14", new CanvasGrf(context));
```

The pixel box runs from the edge of the first pixel, 0.5, to the edge of the last; the Plot is freed when `plotGrid` returns, and clearing the canvas before a drawing is the caller's.

## A cube in 3-D

A `Plot3D` draws a cube's grid as a `Plot` draws an image's: `new Plot3D(frame, graphbox, basebox, options)` takes the boxes as `[x1, y1, z1, x2, y2, z2]`.
Its drawing methods take a backend with the methods of the `Grf3D` interface, which draws in three-dimensional graphics coordinates under the same three rules, or a `Scene`, which records the drawing.
A scene is projected through a 2-D backend, such as `SvgGrf`, or `CanvasGrf` made with `unitSquare`, from any viewpoint and as often as the view changes, without drawing the grid again.

`Orbit.auto(lbnd, ubnd)` gives the automatic view of a box of graphics coordinates: an `orbit` about the box's `center`, and the `window`, the part of the camera's screen that frames the box.
`withAzimuth`, `withElevation` (in degrees), `withDistance` and `withPerspective` give the orbit changed, `camera(center)` gives its camera, and `window.scaled(factor)` shows more of the screen, or with a factor below one less.
`legibleScale(window)` is the scale, in millimeters per world unit, at which a scene's text seen through the window is drawn at the backend's own text size:

```ts
import { FrameSet, Orbit, Plot3D, Scene, SvgGrf, legibleScale } from "starlink-ast";
import { writeFile } from "node:fs/promises";
declare const cube: FrameSet; // read as above, the sky on pixel axes 1 and 2

function cubeGrid(fs: FrameSet, nx: number, ny: number, nz: number,
                  azimuth: number, elevation: number, width: number): string {
  using plot = new Plot3D(fs, [0, 0, 0, 1, 1, 1], [0.5, 0.5, 0.5, nx + 0.5, ny + 0.5, nz + 0.5], "Grid=1");
  const auto = Orbit.auto([0, 0, 0], [1, 1, 1]);
  using orbit = auto.orbit, window = auto.window;
  using scene = new Scene(legibleScale(window));
  plot.grid(scene);
  using turned = orbit.withAzimuth(azimuth), raised = turned.withElevation(elevation);
  using camera = raised.camera(auto.center);
  const height = Math.round(width * (window.y2 - window.y1) / (window.x2 - window.x1));
  using svg = new SvgGrf({ width, height });
  scene.project(camera, window, svg, { pageWidth: width, pageHeight: height });
  return svg.finish();
}

// A cube of 100 by 100 by 100 pixels, from an azimuth of 30 degrees and an elevation of 20.
await writeFile("cube.svg", cubeGrid(cube, 100, 100, 100, 30, 20, 600));
```

The projection stretches the window over the backend's graphics coordinates, 0 to 1 each way, so the image is given the window's aspect ratio.
Text is drawn in the plane the Plot3D put it in; `screenAlignedText: true` draws it facing the camera instead, which reads better in a view the user turns.

## Native text

`toNative(obj, options)` writes an object as AST's Native text, and `fromNative(text)` reads one back.
The text is the C library's, byte for byte, and reads in both, so it is the way to send a WCS from a server, or between Workers.
`options` is `{ comment?: boolean; full?: -1 | 0 | 1 }`, C's `Comment` and `Full`.

```ts
import { fromNative, toNative } from "starlink-ast";
declare const text: string; // Native text, from a server

const obj = fromNative(text);
const compact = toNative(obj, { comment: false, full: -1 });
```

A Region, KeyMap, Table or Channel in Native text throws an `Error` naming its class: this release reads FrameSets, Plots, Plot3Ds, Frames and Mappings only.

## Errors

A failure the library reports throws an `AstError`, whose `code` is the error's name in the AST documentation, `status` its numeric value, and `messages` the message and its context, in the order C reports them; `message` is those lines joined.

```ts
import { AstError, Frame } from "starlink-ast";

try {
  new Frame(2).get("Nonsense");
} catch (e) {
  if (e instanceof AstError) {
    console.log(e.code); // "AST__BADAT"
  }
}
```

Mistakes the package finds before calling the library, an array of the wrong length, an axis out of range, or an argument of the wrong type or one already freed, throw a `RangeError` or a `TypeError`.

## Freeing objects

Every object holds memory in the WebAssembly module, which the JavaScript garbage collector does not see.
An object nobody frees is freed when its wrapper is collected, but large or long-lived objects should be freed when they are done with, by `free()` or by declaring them with `using`:

```ts
import { FitsChan } from "starlink-ast";
declare const header: string;

using chan = new FitsChan();
chan.putCards(header);
{
  using wcs = chan.read();
  // wcs is freed at the end of this block, and chan at the end of the function.
}
```

A method called on a freed object throws an `Error`, and a freed object passed as an argument a `TypeError` that names the parameter.
`free()` on an object already freed does nothing, so an object freed early inside a `using` block is not freed again at its end.

## Reference

The type definitions, `dist/index.d.ts`, document each method.

**Module.** `init`, `initSync`, `version`, `astVersion()`, `fromNative(text)`, `toNative(obj, options?)`, and the `AstError` class; the WebAssembly module's file is exported as `starlink-ast/wasm`.

**FitsChan.** `new FitsChan(options?)`; `putCards`, `putFits`, `cards`, `read`, `write`, `warnings`; `findFits`, `testFits`, `getFitsS`, `getFitsF`, `getFitsI`, `getFitsK`, `getFitsL`, `getFitsCF`, `getFitsCN`; `setFitsS`, `setFitsF`, `setFitsI`, `setFitsK`, `setFitsL`, `setFitsCF`, `setFitsCN`, `setFitsCM`, `setFitsU`; `delFits`, `purgeWCS`, `retainFits`; `putTable`, `putTables`, `getTables`, `setTableSource`, `clearTableSource`; the attribute methods; `class`.

**FitsTable.** `new FitsTable(header?)`, which takes the table's columns from a FitsChan holding a binary table's header; `addColumn(name, type, dims?, unit?)`, `putColumnData`, `getColumnData`, `columnNames`, `removeColumn`, `nrow`, `ncolumn`, `class`.

**Frame.** `new Frame(naxes, options?)`, `Frame.sky`, `Frame.spec`, `Frame.dsbSpec`, a DSBSpecFrame, `Frame.time`, `Frame.flux(specVal?, specFrame?, options?)`, a FluxFrame, `Frame.specFlux(spec, flux, options?)`, a SpecFluxFrame, and `Frame.compound(a, b, options?)`, a CmpFrame; `naxes`; `format`, `formatPoint`, `unformat`, `norm`, `distance`, `offset`, `offset2`, `angle`, `axAngle`, `axDistance`, `axOffset`, `resolve`, `intersect`; `convert(to, domainList?)` and `findFrame(template, domainList?)`, which give a FrameSet or `null`; `pickAxes(axes)`, which gives `{ frame, map }`; `copy`, `class`, `isA` and the attribute methods.
The `specFrame` and `spec` of `Frame.flux` and `Frame.specFlux` may be a SpecFrame or a DSBSpecFrame.

**Mapping.** `Mapping.unit`, `Mapping.shift`, `Mapping.zoom`, `Mapping.window`, `Mapping.matrix(nin, nout, elements)` (row by row, `nout` rows of `nin`), `Mapping.diagonal`, `Mapping.perm`, `Mapping.lut(lut, start, inc)`, `Mapping.series` and `Mapping.parallel`; `nin`, `nout`; `tran`, `tranPoint`, `rate(at, ax1, ax2)`, the derivative of output `ax1` with respect to input `ax2`; `mapSplit(inAxes)`, which gives `{ outAxes, map }` or `null`; `invert`, `simplify`, `copy`, `class`, `isA` and the attribute methods.

**FrameSet.** `new FrameSet(frame, options?)`; `nframe`, `base` and `current`, which take a Frame index, `"base"` or `"current"`; `frame`, `addFrame(which, map, frame)`, `removeFrame`, `remapFrame(which, map)`, `mapping(from, to)`, `findIdent`, `frameAttr`, `frameIsA` and `setFrameAttr`; `simplify`, which gives a FrameSet; and every Frame and Mapping method.

# JavaScript API design

Status: draft for review, 2026-12-08.
This is the proposal to iterate on with the CARTA and Firefly developers in [Starlink/starlink-ast-rs#12](https://github.com/Starlink/starlink-ast-rs/issues/12); nothing in it is built.
The implementation plan is written after that review, since three of the review questions (aliasing, constructor shape, the package name) reshape the wrapper surface; the Rust additions of section 9 that no review answer touches may start first.
A reviewer acting as the builder has read this draft; its questions are answered in the text.
Related: the browser FITS plotter design, [`2026-11-21-wasm-fits-plotter-design.md`](2026-11-21-wasm-fits-plotter-design.md), whose binding and build script this work generalizes; the Plot design, [`2026-10-30-plot-design.md`](2026-10-30-plot-design.md); the port design's "CFFI shim" section, [`2026-04-20-rust-port-design.md`](2026-04-20-rust-port-design.md), whose handle model this does not use.

## Intent

Two astronomical viewers want the Rust port of AST in the browser.
CARTA compiles the C library with Emscripten today and wraps it in its own TypeScript; Firefly has its own JavaScript WCS, projection, spectral and FITS header code and is considering replacing all of it with AST, the Rust port in the browser and the Java binding on the server.
Issue #12 opened the question of a JavaScript interface to the WebAssembly build, so that one npm package, published from this repository, serves both.
The thread settled most of the straw-man's questions; this document turns those answers and the two projects' gap lists into a design for a first release, and names what the release after it adds.

The first release is the core and Firefly's gap list: enough that Firefly can drop its WCS and FITS header code, and CARTA can replace everything in its wrapper except plotting.
Plot and Plot3D through a JavaScript drawing backend are the release behind it.

## Goals

- **One npm package** with an ES module, TypeScript definitions and the WebAssembly, built from a new crate in this repository over the Rust API, and published by the release workflow from this repository on a tag of its own.
- **Headers in and out.** Read a FITS header in any FitsChan encoding, including SIP, TPV, DSS and `-TAB` with the tables supplied from JavaScript, write a FrameSet back as FITS-WCS, and use the FitsChan as a general FITS header parser: find, read, write and delete cards.
- **Native text in and out,** as the exchange format between a server and the browser.
- **Objects built directly:** the Frame classes and the simple Mappings, compound Frames and Mappings, FrameSets.
- **FrameSet operations:** frames by index, base and current, add and remove, the mapping between two frames, find a frame from a template, convert, and selection of an alternate WCS by its `Ident`.
- **Axis selection:** pick axes from a frame and split a mapping, so a cube yields a 2-D sky WCS and a 1-D spectral WCS.
- **Transforms** on one `Float64Array` per axis, with optional output arrays, and single points with little overhead; invert and simplify.
- **Formatting and parsing** of axis values, and the sky geometry calls: distance, offset, offset2, angle, axAngle, axDistance, axOffset, norm, resolve, intersect.
- **Attributes by name** on every Frame, Mapping, FrameSet and FitsChan, in the C library's syntax, so the AST documentation's attribute reference applies unchanged.
- **FitsChan warnings** readable as a list.
- **Errors thrown** as an `Error` subclass carrying the AST code and messages; an untransformable point is `NaN`, never an exception.
- **Lifetime:** `free()`, `Symbol.dispose` for `using`, and cleanup of unreferenced objects through weak references.
- **Tested in Node in CI**, with the TypeScript definitions type-checked.

## Non-goals

- Plot and Plot3D, and the JavaScript drawing backend they need; the next release, sketched in "Later releases".
- Region classes, KeyMap and Table as JavaScript classes.
  A `-TAB` table map is a plain object.
- YamlChan and XmlChan, which are not ported, and so ASDF and STC.
- Typed per-attribute properties (`frame.system`); a later layer over the generic API, if wanted.
- A CommonJS build, a Node-specific build, or a build for one bundler.
- Multi-dimensional `-TAB` coordinate arrays: the C library supports only one-dimensional ones, and the port follows it.
  Firefly asked whether they are planned; that is an upstream question for the C library.
- Zero-copy point buffers in WebAssembly memory; added later if measurements show the copies matter.
- Rebuilding the browser plotter page on the package; a follow-on.
- The C-ABI shim's semantics: shared handles (`astClone`), the `astBegin`/`astEnd` stack, a last-error query.

## Anti-goals

- Names, attribute syntax, values or error messages that differ from the AST documentation's where they need not.
  A user should be able to read SUN/211 and use the package.
- Two JavaScript objects that refer to one AST object.
  Every object is owned by its JavaScript wrapper; copies are explicit.
- Logic in the binding that belongs in the library.
  When the binding needs something the Rust API lacks, the Rust API grows, with tests; the binding converts types and marshals.
- Heuristics in the binding: guessing a header's format, treating a value as bad by a tolerance, or mending inputs.
  CLAUDE.md's rules on heuristics apply to the binding as to the port.
- Silent loss: a point that cannot be transformed is `NaN`, never zero or dropped; a failure always throws, with AST's code and messages.
- Any change to the Rust public API's shape for the binding's convenience, or any `Mutex`, allocation or extra work in the Frame attribute setters (the SCUBA-2 hot path, CLAUDE.md).

## Background

### What CARTA uses

CARTA's `wasm_src/ast_wrapper/index.d.ts` (read 2026-12-08) declares the surface its viewer uses, over opaque handles typed as empty interfaces `AstObject`, `FrameSet`, `Frame`, `Mapping`, `FitsChan` and `SpecFrame`:

- attributes by name: `set(obj, settings)`, `clear(obj, attrib)`, `getString(obj, attrib)`, `setI`, `setD`;
- FitsChan: `emptyFitsChan()`, `putFits(fitsChan, card)`, `getFrameFromFitsChan(fitsChan, checkSkyDomain)`;
- FrameSets and Frames: `frame(numAxes, options)`, `addFrame`, `convert(from, to, domainList)`, `invert`, `copy`, `deleteObject`, and helpers that pick the sky or spectral part of a FrameSet and the mapping between two FrameSets;
- Mappings: `shiftMap2D`, `scaleMap2D`, and a rest-frame spectral mapping;
- transforms: `transformPointArrays(frameSet, xIn, yIn, forward)` returning `{x, y}` of `Float64Array`s, `transformPoint`, their 3-D forms, `normalizeCoordinates`, a transform grid;
- axis values: `format`, `getFormattedCoordinates`, `getWCSValueFromFormattedString`, `axDistance`, `geodesicDistance`;
- spectral and time helpers built on SpecFrame and TimeFrame: `transformSpectralPoint`, `parseDateToMJD`, `convertMJD`, `formatMJDToDate`;
- errors through `getLastErrorMessage()` and `clearLastErrorMessage()`;
- `plot(frameSet, imageX1, imageX2, imageY1, imageY2, width, height, paddings, options)` onto a canvas set with `setCanvas`, with colors and fonts.

Everything but `plot` is expressible with the first release; the helpers are a few lines each over the generic calls.

### What Firefly needs

From the thread (2026-11-24): a FitsChan read in every encoding, with `-TAB` tables supplied separately from the header; constructors for Frame, SkyFrame, SpecFrame, CmpFrame and for UnitMap, ShiftMap, ZoomMap, WinMap, MatrixMap, PermMap and compound maps, to convert between pixel-origin conventions, account for cropped or binned images, and convert between sky systems with no image; `pickAxes` and `mapSplit`, and a way to fix a pixel axis at a value; the sky geometry calls; warnings as a list; Native text as the format a server sends a WCS in; selection of an alternate WCS by `Ident`; output arrays passed in and cheap single-point calls; `NaN` both ways; `init` taking a URL or bytes; cleanup of unfreed objects through a `FinalizationRegistry`.
Firefly does not need Plot.
Since then (2026-12-08) Firefly has said it is considering dropping all its WCS and FITS header parsing code for AST, so the FitsChan card API is in scope as a header parser.

### What the Rust port has (2026-12-08)

- Every Mapping, Frame and Region class, FrameSet, Plot and Plot3D, FitsChan, FitsTable, KeyMap, Table, and the Native, MOC and STC-S channels.
  Not YamlChan or XmlChan.
- `starlink_ast::attributes::Attributes`, behind the `attribute-strings` feature: `set_attributes`, `set_attribute`, `get_attribute`, `test_attribute` and `clear_attributes`, a port of the C library's per-class attribute chain, checked byte for byte against C.
  Implemented for every `Frame` (so FrameSet, Plot and Plot3D) and for FitsChan; not for a standalone Mapping, a Region or another Channel.
  It is in use: the egui demo (`crates/ast-plot-demo`) applies its settings string to the Plot through `set_attributes`, and the browser plotter applies its Plot and FitsChan settings the same way, so section 4 below adds no parser.
- `AnyObject`, the closed enum a Channel read returns, with `as_frame`, `as_mapping`, `into_frame`, `into_mapping`, `from_mapping` and a public `class_name`; no mutable accessors and no `from_frame`.
  The class name of a bare `dyn Mapping` or `dyn Frame` comes from `serial::mapping_class_name` and `frame_class_name`, which give the name a dump's `Begin` line carries without dumping; both are crate-private.
- Points as one slice per axis (`Points::new`), `Mapping::transform` and `transform_into`, `BAD_VALUE` of `-f64::MAX` on output and `NaN` accepted on input; and `Mapping::transform_into_nan`, the entry of the NaN-as-bad protocol, which expects `NaN` for a bad input and writes `NaN` for a bad output, so that a compound mapping substitutes once at each end of its chain rather than at every stage.
- `AstError` with `code()`, `message()` and `context()`.
- FitsChan: `put_cards`, `put_fits`, `find_fits`, `get_fits_*`, `set_fits_*`, `del_fits`, `purge_wcs`, `retain_fits`, `card`, `set_card`, `ncard`, `read`, `write`, `put_table`, `put_tables`, `get_tables`, `set_table_source` (a `TableSource: Send` trait), and warnings as `ASTWARN` cards, as in C.
- FitsTable: `add_column`, `put_column_data` and `get_column_data` over `ColumnData` (byte, short, int, 64-bit int, float, double and string columns).
- `from_native_string` and `NativeChannel::with_string_sink` for Native text.
- `crates/ast-plotter-wasm`: a narrow wasm-bindgen binding for the browser plotter, with `wasm-bindgen` pinned exactly at 0.2.130, built by `tools/build_plotter.sh` (rustup's cargo, `wasm32-unknown-unknown`, the pinned `wasm-bindgen-cli`, no `wasm-pack`), smoke-tested in Node, and built and clippy-checked for wasm32 in CI with its native tests run.
  On wasm32 the crate reads the clock through `js-sys`.
  Module sizes measured for the thread: 3.0 MB raw and 0.70 MB brotli for read, transform and format; 3.4 MB and 0.81 MB with Native and FITS writing.
- `starlink-ast-capi`, the C-ABI shim, is unstarted, so this is the first binding over the Rust API.
  The shim's planned handle model (`Arc<RefCell<AnyObject>>`) exists to restore C's shared handles and does not apply here.
- wasm-bindgen 0.2.130 emits a `Symbol.dispose` method on every exported class (since 0.2.104), frees unreferenced objects through a `FinalizationRegistry` where the runtime has one (automatic since 0.2.91), and its `init` takes an options object with `module_or_path` (since 0.2.93).
  The thread's requests under "Freeing objects" and "Module format" therefore cost nothing.

## Approaches

### The object model

**A. One opaque class.**
A single `AstObject` class wraps the closed enum; every method is on it; a method applied to an object of the wrong class throws, as in C.
Least binding code and exactly C's model, so CARTA's wrapper carries over line for line; but TypeScript cannot tell a FitsChan from a Frame, every call is checked at run time, and the documentation is one flat list.

**B. A few role classes.**
`FitsChan`, `FitsTable`, `Mapping`, `Frame` and `FrameSet`, each wrapping one owned Rust value and carrying the methods of that role.
A `FrameSet` has the `Frame` and `Mapping` methods as well as its own, since in AST a FrameSet is both; wasm-bindgen cannot export inheritance, so those methods are generated onto it.
`obj.class` names the AST class (`"SkyFrame"`, `"ZoomMap"`), and attributes by name reach every attribute of every class.
TypeScript sees the right methods per role, the binding code is moderate, and the AST documentation still maps one to one through the generic attribute API.
Both consumers said a few types suffice.

**C. A class per AST class, generated.**
`SkyFrame` with a `system` property and so on, generated with the generic API from one table of attribute names and types.
The best TypeScript, but hundreds of attributes, a table that does not exist yet, and neither consumer needs it now.
It is a later layer over B, not an alternative to it.

**Pick: B.**

### The package's structure

**A1. The wasm-bindgen output is the package.**
The generated module, its `.d.ts` and the `.wasm`, with every nicety done in Rust through `js-sys`.
No second layer to keep in step; but an `Error` subclass that `instanceof` recognizes, argument validation with `TypeError` and `RangeError`, plain-object table maps and a stable surface independent of wasm-bindgen's codegen are each clumsier from Rust.

**A2. A thin TypeScript layer over the wasm-bindgen output.**
The package's entry point is a hand-written module that re-exports the generated classes and holds only what wasm-bindgen cannot express well: `AstError`, `init` with its documented signature, argument validation, and the few conversions (table maps, `putCards` from an array).
Two layers, but the second is small and is where the public contract is written down.

**Pick: A2, kept thin.**
Anything the layer does beyond those four jobs is a sign it is taking on library logic.

### Build and publish

**wasm-pack** wraps `cargo build`, `wasm-bindgen` and `wasm-opt` and writes a `package.json`.
It adds a tool whose version must agree with the pinned `wasm-bindgen`, which is the coupling `tools/build_plotter.sh` already manages explicitly, and it is lightly maintained.

**The repository's explicit script**, extended: rustup's cargo for `wasm32-unknown-unknown` in release with LTO, the pinned `wasm-bindgen-cli` with `--target web`, `wasm-opt -Oz` when installed, then the TypeScript compile and the Node tests.
`package.json` is written by hand and committed.

**Pick: the explicit script.**

These three picks are Claude's, pending the user's and the consumers' review.

## Constraints

- wasm-bindgen exports classes, free functions, numbers, strings, typed arrays and `JsValue`; not inheritance, trait objects, Rust enums with data, or union parameter types.
  A parameter that accepts a `Frame` or a `FrameSet` is a `JsValue` the binding downcasts.
- `wasm32-unknown-unknown` has one thread.
  A JavaScript function is not `Send`; wrapping one as a `TableSource` needs an `unsafe impl Send` with a justifying comment, compiled for wasm32 only (CLAUDE.md: `unsafe` outside the shim needs justification and review).
- Every array crosses the boundary by copy: wasm-bindgen copies a `&[f64]` argument into WebAssembly memory and a `&mut [f64]` or returned `Vec<f64>` back out.
- A Rust panic traps the instance, wasm-bindgen throws a `RuntimeError`, and the instance is unusable afterwards.
  The library has no known panics; one is a bug to report.
  The browser plotter replaces its Worker in that case, and an application may do the same.
- The module is about 3.5 MB raw and under 1 MB compressed, whatever subset is called, since nearly the whole library links in.
- `starlink-ast` is at 0.1.0 and its API may still change; the package is 0.x with it, and this document says what is expected to change.
- The crate is LGPL-3.0-or-later; the npm package carries the same license.
- Objects cannot cross Workers or realms; Native text does.

## Design

### 1. Layout

```
crates/ast-js/                 # Rust: the binding crate (placeholder name; never on crates.io)
  Cargo.toml                   # cdylib + rlib; starlink-ast with attribute-strings; wasm-bindgen pinned; publish = false
  src/lib.rs                   # plain Rust, testable natively: marshaling and the helpers below
  src/wasm.rs                  # #[wasm_bindgen] wrappers, compiled for wasm32 only
  tests/                       # native tests of the plain-Rust layer
js/                            # the npm package (name is a placeholder)
  package.json                 # hand-written: name, version, exports, files, license
  src/index.ts                 # the thin layer: init, AstError, validation, re-exports
  test/                        # Node tests over the built package
  README.md                    # the API, with examples that are type-checked
  dist/                        # written by the build: glue, .d.ts, .wasm, compiled layer
tools/build_js.sh              # cargo build (wasm32, release, LTO) → wasm-bindgen --target web → wasm-opt → tsc → node --test
```

The crate is never published: the npm package is built from it, so its name matters only inside the repository, and it is `ast-*` like the other internal crates (`ast-plotter-wasm`, `ast-bench`) rather than `starlink-ast-*` like the published ones.
The `wasm-bindgen` pin moves to the workspace's `[workspace.dependencies]` so that `ast-plotter-wasm` and the new crate cannot pin different versions; the build scripts check the CLI against it as `build_plotter.sh` does now.

### 2. Module and loading

The package is an ES module.

```ts
import init, { FitsChan, FrameSet, Frame, Mapping, AstError } from "starlink-ast"; // name TBD
await init();                       // loads the .wasm beside the module (new URL(..., import.meta.url))
await init(url);                    // or from a URL, string, Request or Response
await init(bytes);                  // or from a BufferSource, as in Node
initSync(bytes);                    // synchronous, for callers that have the bytes
```

Bundlers that understand `new URL(..., import.meta.url)` (webpack 5, Vite, Rollup) pick the `.wasm` up as an asset; a caller that hosts it elsewhere passes the URL.
A call before `init` throws.
There is one instance per realm; a Worker initializes its own and receives objects as Native text.
`version` is the package's version and `astVersion` the version string the library reports for the AST it ports (`"ast 9.6.0"` today).

### 3. Classes and ownership

Five classes: `FitsChan`, `FitsTable`, `Mapping`, `Frame` and `FrameSet`.
Each wraps one owned Rust value: a `FitsChan`, a `FitsTable`, a `Box<dyn Mapping>`, a `Box<dyn Frame>`, a `FrameSet`.

- `obj.class` is the AST class name.
  There are no `SkyFrame` or `ZoomMap` classes; a `Frame` whose `class` is `"SkyFrame"` has every SkyFrame attribute through `set` and `get`.
- `type FrameLike = Frame | FrameSet` and `type MappingLike = Mapping | FrameSet`.
  Every parameter that takes a frame or a mapping takes the union; return types are the concrete class.
- A `FrameSet` has every `Frame` method, applied to its current Frame, and every `Mapping` method, applied to its base-to-current Mapping, as in C.
- **Ownership.** Every object is owned by the JavaScript object that holds it.
  A method that returns an object returns a new one: `frameSet.frame(i)` is a copy of the Frame, `frameSet.mapping(a, b)` a new Mapping, `mapping.simplify()` a new Mapping.
  `copy()` is the deep copy.
  Nothing aliases, so freeing one object never affects another.
  This differs from C, where `astGetFrame` returns a pointer to the FrameSet's own Frame; see "For review by CARTA and Firefly".
- To change a FrameSet's current Frame, call `set` on the FrameSet: it applies to the current Frame and keeps the FrameSet's integrity, as `astSet` does.
  A non-current Frame is changed by making it current first.
- A Channel read returns the wrapper for the class read: `FrameSet` for a FrameSet, `Frame` for any Frame class, `Mapping` for any Mapping class.
  A Region, a Plot, a KeyMap, a Table or a Channel read from Native text throws an `Error` (not an `AstError`, since it is a limit of this release, not of AST) naming the class.

### 4. Attributes by name

On `Frame`, `Mapping`, `FrameSet` and `FitsChan`:

```ts
set(settings: string): void;              // "System=ICRS, Epoch=2020.0, Label(1)=RA"
get(name: string): string;                // astGetC's text
test(name: string): boolean;
clear(names: string): void;               // "Epoch, Equinox"
setAttr(name: string, value: string | number | boolean): void;   // one assignment; a number formats as JavaScript prints it
getNumber(name: string): number;          // Number(get(name)); NaN for a value that is not a number
getBoolean(name: string): boolean;        // get(name) === "1"
```

Names, syntax, accepted values, returned text and error codes and messages are the C library's, through `starlink_ast::attributes`, so the attribute reference in SUN/211 applies unchanged, including per-axis names such as `Label(2)` and `System(1)` on a CmpFrame.
Object's `ID`, `Ident`, `UseDefs` and `Class` work on everything.
`Nobject`, `ObjSize` and `RefCount` have no value in the Rust library and throw.
`getNumber` carries the 15 significant digits `astGetC` formats; a full-precision typed layer is approach C, later.
`FitsTable` has no attribute methods in this release: the Rust layer has no string chain for Table and KeyMap (`Nrow`, `Ncolumn`, `ColumnLenC(col)`, `KeyError`, `SortBy` and the rest), porting one is a work item of its own with a C probe, and `-TAB` needs none of it; the typed `nrow`, `ncolumn` and `columnNames()` cover what callers read, and the README says so.

Constructors take an options string, as the C constructors do: `Frame.sky("System=Galactic")`.

### 5. Points, transforms and bad values

Points are one `Float64Array` per axis, AST's and CARTA's layout.

```ts
tran(inputs: Float64Array[], forward = true, outputs?: Float64Array[]): Float64Array[];
tranPoint(point: number[], forward = true): number[];
```

A mapping's input and output counts need not agree, and the arrays follow the direction.
A forward transform takes `nin` arrays and returns `nout`; an inverse one takes `nout` arrays and returns `nin`.
All the arrays of one call have one length, and `outputs`, when given, has the returned count at that length and is filled and returned, so a redraw loop allocates nothing in JavaScript.
`tranPoint` likewise takes `nin` numbers forward and `nout` inverse and returns the other count.
For example `Mapping.perm([1, 2], [1, 2, -1], [z])` takes two arrays forward and returns three, the third filled with `z`, and takes three arrays inverse and returns two.
The case arises from headers, not only from constructed mappings: an integral-field image has two pixel axes and three world axes, right ascension, declination and wavelength varying across the image (`NAXIS = 2`, `WCSAXES = 3`), so the FrameSet read from it takes two pixel arrays forward and returns three, and `formatPoint` of a pixel position gives three strings.
A length or count that does not match throws a `RangeError` before anything is called.

**Bad values are `NaN` in both directions.**
A `NaN` input is a bad value and a bad output is `NaN`; `BAD_VALUE` (`-f64::MAX`) never reaches JavaScript, and no other value is ever changed.
That is the contract; which Rust entry delivers it is settled by the validation step in section 9 before the binding is written, and the contract is the same either way.
The Rust library has two entries: `transform_into`, which takes `NaN` or `BAD_VALUE` as a bad input and writes `BAD_VALUE` for a bad output, and `transform_into_nan`, the entry of its NaN-as-bad protocol, which expects `NaN` in and writes `NaN` out and which compound mappings thread through their stages so a chain substitutes once at each end.
With the first the binding makes one pass over the outputs, turning `BAD_VALUE` into `NaN`; with the second it makes none.
The protocol was an experiment that 24 of the 44 Mapping classes have opted into, and it has not been benchmarked against `transform_into` across the corpus, so the binding does not rely on it until it has been.

**Copies.** Inputs are copied into WebAssembly memory and outputs copied out; output arrays passed in save the allocation, not the copy.
A single point is one small copy each way, with no allocation on the JavaScript side.
A buffer type living in WebAssembly memory that `tran` fills in place is a later addition, if a consumer measures the copies and finds them to matter.

**The readout path.**
A viewer reports the WCS position under the pointer on every mouse move: one single-point transform and one `format` per axis, as fast as it can be done, and CARTA's wrapper has a call for exactly that.
So `tranPoint` and `format` are held to a budget: the binding does nothing per call beyond copying the point in and the result out, with no allocation in WebAssembly memory and no validation beyond the counts, and `formatPoint(point)` formats every axis in one crossing and returns one string per axis, never a joined string, so a viewer can place each coordinate in its own part of the display and a readout is two calls into WebAssembly rather than one plus `naxes`.
A microbenchmark of the readout path, `tranPoint` then `formatPoint` through a FitsChan-read FrameSet, runs with the package's tests and its figure is recorded in `docs/perf/` as the transform benchmarks are, so a regression is visible; the first figure to beat is CARTA's Emscripten wrapper's on the same machine.
A fused call that transforms the point and returns the formatted string of each axis in one crossing, with the numbers never returned, is not in the design: it would exist only because of the WebAssembly boundary, so it is added only if that microbenchmark shows the two-call path measurably slower at mouse-move rates, and then as a FrameSet method documented as a shortcut for `tranPoint` followed by `formatPoint`, with the same results.

### 6. Errors

```ts
class AstError extends Error {
  readonly code: string;        // "AST__BADIN", as the AST documentation names it
  readonly status: number;      // the numeric status value
  readonly messages: string[];  // the message, then each context line, in the order C would report them
}
```

`message` is the lines joined by newlines and `name` is `"AstError"`, so an uncaught one prints as AST would print it.
Every failure the Rust library reports throws one; `instanceof AstError` works.
Misuse the binding detects before calling the library (wrong array counts or lengths, an axis out of range, a freed object) throws `RangeError` or `TypeError`.
A point that cannot be transformed is `NaN`, not an error, so transform loops need no `try`.
FitsChan warnings are not errors; they are read as a list (section 8).

### 7. Lifetime

Every object has `free()` and `[Symbol.dispose]()`, so `using fs = fitsChan.read()` frees it at the end of the block (TypeScript 5.2 and newer, or a runtime with explicit resource management).
An object the caller never frees is freed when the garbage collector collects its wrapper, through wasm-bindgen's `FinalizationRegistry`, in every current browser and Node.
Long-lived or large objects should still be freed explicitly, since the collector does not see WebAssembly memory pressure.
A method called on a freed object throws.

### 8. The surface

Names are the C functions' without the `ast` prefix, in camelCase (`findFits`, `purgeWCS`, `pickAxes`), so SUN/211 applies.
The casing is JavaScript's convention, not SUN/211's: Node's own API (`readFileSync`, `nextTick`), the web platform (`getElementById`, `requestAnimationFrame`) and the TypeScript style guides all write methods and properties in camelCase and classes in PascalCase, as this crate's Rust API writes them in snake_case because that is Rust's.
SUN/211 supplies only the words.
How an acronym is cased inside a name (`purgeWCS` as Node's `getUTCDate`, or `purgeWcs` as Google's TypeScript guide would have it) is part of review question 2.
Axis numbers and frame indices are 1-based, as in the AST documentation and the Rust API.

**Module functions.**

```ts
init, initSync, version, astVersion
fromNative(text: string): FrameSet | Frame | Mapping;
toNative(obj: FrameLike | MappingLike, options?: { comment?: boolean; full?: -1 | 0 | 1 }): string;
```

`fromNative` and `toNative` are a Native Channel over a string, the format the C library writes byte for byte; it is the exchange format between a server and the browser, and it is stable across releases of AST.

**FitsChan.**

```ts
new FitsChan(options?: string);                          // "Encoding=FITS-WCS, TabOK=1"
putCards(cards: string | string[]): void;                // one string: astPutCards' concatenated 80-character cards; an array: one card each
putFits(card: string, overwrite = false): void;
read(): FrameSet | Frame | Mapping | null;
write(obj: FrameLike | MappingLike): number;             // the number of objects written, 0 when the encoding cannot represent it
findFits(name: string, inc: boolean): string | null;     // "%f" for any card, as in C
testFits(name?: string): boolean;
getFitsS(name?: string): string | null;  getFitsF(name?: string): number | null;  getFitsI(name?: string): number | null;
getFitsL(name?: string): boolean | null; getFitsCF(name?: string): [number, number] | null; getFitsCN(name?: string): string | null;
setFitsS(name, value, comment?, overwrite?): void;  setFitsF, setFitsI, setFitsL, setFitsCF, setFitsCN, setFitsCM, setFitsU likewise
delFits(): void;  purgeWCS(): void;  retainFits(): void;
cards(): string[];                                       // every card, leaving Card where it was
warnings(): string[];                                    // the ASTWARN blocks, one string per warning
putTable(table: FitsTable, extname: string): void;
putTables(tables: Record<string, FitsTable>): void;
getTables(): Record<string, FitsTable>;
setTableSource(source: (extname: string, extver: number, extlevel: number) => FitsTable | null | undefined): void;
clearTableSource(): void;
```

`Card`, `Ncard`, `Encoding`, `TabOK`, `Warnings` and the other FitsChan attributes are set and read by name.
`TabOK` must be positive for `-TAB` axes to be read, as in C; the README says so beside `setTableSource`.
A missing card or an undefined value reads as `null`, where C returns 0 and leaves the value alone.

**FitsTable.**

```ts
new FitsTable(header?: FitsChan);
addColumn(name: string, type: "byte" | "short" | "int" | "long" | "float" | "double" | "string", dims?: number[], unit?: string): void;
putColumnData(name: string, data: Float64Array | Float32Array | Int32Array | Int16Array | Uint8Array | BigInt64Array | string[]): void;
getColumnData(name: string): Float64Array | Float32Array | Int32Array | Int16Array | Uint8Array | BigInt64Array | string[];
columnNames(): string[];  nrow: number;  ncolumn: number;  removeColumn(name: string): void;
```

Enough to build a `-TAB` lookup table from typed-array columns, which is what Firefly's server sends.

**Frame, and FrameSet acting on its current Frame.**

```ts
new Frame(naxes: number, options?: string);
Frame.sky(options?: string): Frame;   Frame.spec(options?: string): Frame;   Frame.time(options?: string): Frame;
Frame.compound(a: FrameLike, b: FrameLike, options?: string): Frame;        // a CmpFrame
naxes: number;
format(axis: number, value: number): string;
formatPoint(point: number[]): string[];                                    // format on every axis, in one call
unformat(axis: number, text: string): { value: number; nchars: number };
norm(point: number[]): number[];
distance(a: number[], b: number[]): number;
offset(a: number[], b: number[], offset: number): number[];
offset2(a: number[], angle: number, offset: number): { point: number[]; angle: number };
angle(a: number[], b: number[], c: number[]): number;
axAngle(a: number[], b: number[], axis: number): number;
axDistance(axis: number, v1: number, v2: number): number;
axOffset(axis: number, v: number, dist: number): number;
resolve(a: number[], b: number[], c: number[]): { point: number[]; d1: number; d2: number };
intersect(a1: number[], a2: number[], b1: number[], b2: number[]): number[];
convert(to: FrameLike, domainList = ""): FrameSet | null;
findFrame(template: FrameLike, domainList = ""): FrameSet | null;
pickAxes(axes: number[]): { frame: Frame; map: Mapping };
copy(): Frame;
```

`Frame.sky`, `Frame.spec` and `Frame.time` return a `Frame` whose `class` is `"SkyFrame"`, `"SpecFrame"` or `"TimeFrame"`; a DSBSpecFrame or FluxFrame comes from a FitsChan read and has no constructor in this release.

**Mapping, and FrameSet acting on its base-to-current Mapping.**

```ts
Mapping.unit(ncoord: number): Mapping;
Mapping.shift(shifts: number[]): Mapping;
Mapping.zoom(ncoord: number, factor: number): Mapping;
Mapping.window(ina: number[], inb: number[], outa: number[], outb: number[]): Mapping;
Mapping.matrix(nin: number, nout: number, elements: number[]): Mapping;    // row-major, nout rows of nin
Mapping.diagonal(diag: number[]): Mapping;                                 // a diagonal MatrixMap
Mapping.perm(inperm: number[], outperm: number[], constants?: number[]): Mapping;
Mapping.series(a: MappingLike, b: MappingLike): Mapping;  Mapping.parallel(a: MappingLike, b: MappingLike): Mapping;
nin: number;  nout: number;
invert(): void;                                                            // toggles Invert in place, as astInvert
simplify(): Mapping;
tran(inputs: Float64Array[], forward = true, outputs?: Float64Array[]): Float64Array[];
tranPoint(point: number[], forward = true): number[];
mapSplit(inAxes: number[]): { outAxes: number[]; map: Mapping } | null;
rate(at: number[], ax1: number, ax2: number): number;
copy(): Mapping;
```

`Mapping.perm` keeps `astPermMap`'s rules: `inperm` has `nin` entries and `outperm` `nout`, a positive entry names an axis, a negative entry `-i` takes `constants[i - 1]`, and zero gives a bad value.
Fixing a pixel axis at a value, which Firefly asked for, is the PermMap idiom the AST guide describes, and the README carries the example: the 2-D plane at pixel `z` of a 3-D cube is `Mapping.perm([1, 2], [1, 2, -1], [z])`, which takes `(x, y)` to `(x, y, z)`, in series before the cube's mapping.

**FrameSet.**

```ts
new FrameSet(frame: FrameLike, options?: string);
nframe: number;  base: number;  current: number;                          // Base and Current are settable
frame(which: number | "base" | "current"): Frame;                          // a copy
addFrame(iframe: number | "base" | "current", map: MappingLike, frame: FrameLike): void;
removeFrame(iframe: number | "base" | "current"): void;
remapFrame(iframe: number | "base" | "current", map: MappingLike): void;
mapping(from: number | "base" | "current", to: number | "base" | "current"): Mapping;
findIdent(ident: string): number | null;                                   // the index of the first Frame whose Ident matches
copy(): FrameSet;
```

plus every `Frame` and `Mapping` method above.
`findIdent` is the helper Firefly asked for: a FitsChan read gives the primary and alternate WCS as Frames whose `Ident` is `" "`, `"A"`, `"B"`, so `fs.current = fs.findIdent("A")` selects the alternate description.

### 9. Changes the Rust side needs

Each is an addition to `starlink-ast`'s public API, with tests and a `CHANGELOG.md` entry, not a workaround in the binding.

1. **Attributes by name for a standalone Mapping.**
   `Attributes` is implemented for every `Frame` and for `FitsChan`; a `dyn Mapping` has no implementation, so `Invert`, `Report`, `Nin`, `Nout`, `IsLinear`, `IsSimple`, `TranForward`, `TranInverse` and Object's names cannot be set or read by string on a ZoomMap.
   A blanket implementation for `Mapping` cannot coexist with the one for `Frame` (a FrameSet is both), so the shape is for the builder; the chain is C's `mapping.c` and `object.c` functions, which the module already has for the Frame case.
   The open `PLAN.md` row on `Invert` and `Report` on a Frame that is not a FrameSet is separate and stays open.
2. **FitsChan warnings as a list.**
   `FitsChan::warnings()` returning the `ASTWARN` blocks as strings, one per warning, so a Rust caller has it too.
3. **A `TableSource` from a JavaScript function.**
   In the binding crate: a wrapper holding a `js_sys::Function`, calling it with `EXTNAME`, `EXTVER` and `EXTLEVEL` and taking back a `FitsTable` or nothing, with `unsafe impl Send` justified by wasm32's single thread and compiled for wasm32 only.
4. **The `wasm-bindgen` pin** as a workspace dependency.
5. **Naming and converting a bare Frame or Mapping.**
   The library knows every class's name: `AnyObject::class_name` is public, and `serial::mapping_class_name` (added so the simplifier's trace could name a Mapping without dumping it) and `frame_class_name` give a bare `dyn Mapping` or `dyn Frame` the name its dump's `Begin` line carries, but both are crate-private; and `AnyObject` has `from_mapping` but no `from_frame`.
   A wrapper holding a `Box<dyn Frame>` or `Box<dyn Mapping>` needs a public route to both: to report `class`, and to hand the object to `Channel::write`.
   Either the two name functions made public (as `Frame::class_name` and `Mapping::class_name`, or as free functions) and `AnyObject::from_frame` added, or `as_frame_mut` and `as_mapping_mut` on `AnyObject` so the wrappers hold an `AnyObject` instead; the builder chooses, and either is small.
6. **A crate version constant.**
   `constants::PACKAGE_STRING` is the AST version string; `version` needs the crate's own version, which `env!("CARGO_PKG_VERSION")` gives the binding without a library change, and `astVersion` is `PACKAGE_STRING`.
7. **Settle the NaN-as-bad transform protocol before `tran` is written.**
   `transform_into_nan` was added as an experiment: 24 of the 44 Mapping classes override it and the rest inherit a default that runs `transform_into` and converts, so each opted-in class carries a second kernel beside its `transform_into`, and the two have not been compared across the corpus.
   `docs/issues/bad-value-and-nan-cost.md` records the question as an open discussion with nothing decided.
   The step: audit every override for logic duplicated from `transform_into` rather than shared with it; time the two entries on the `bench` set and the sweep with `ast-bench run --nan` against the plain run, on the shapes the viewers use (one point, a few thousand points, a FitsChan chain); and confirm `ast-bench bits`, which already requires the two paths to agree bit for bit, still holds.
   Then decide, and record the decision in that document and `PLAN.md`: the protocol stays as the bulk path, with a test that every Mapping class either overrides it sharing its kernel with `transform_into` or inherits the default, so a new class cannot be half in; or `transform_into` becomes the one kernel, `transform_into_nan` goes, and the binding makes its one pass.
   This step needs nothing from the consumers' review and can start now.

Nothing else: the Rust API has every operation in section 8 (`Frame::convert_to` takes both frames mutably, as C does, which the binding borrows accordingly).
If the builder finds one missing, it is added to `starlink-ast`.

### 10. Testing and CI

- **Native Rust tests** of the binding crate's plain-Rust layer: bad-value to `NaN` conversion, class dispatch from `AnyObject` to wrapper, `putCards` from a string and from an array, warnings collection, PermMap constants, output-array shape checks.
- **Node tests** over the built package, run by `node --test` on Node 24, the current LTS and the first with `Symbol.dispose` and `using` built in (the package itself needs only ES modules, WebAssembly and, for automatic cleanup, a `FinalizationRegistry`): a FITS header fixture from `crates/starlink-ast/tests/fixtures/` read and transformed, its values compared with values the Rust library produced natively, committed beside the test and regenerated by a Rust test that fails on drift; a FITS to FrameSet to Native to FrameSet to FITS round trip; an unreadable header throwing an `AstError` with the C library's code; `NaN` in and out; `free`, `using` and use after free; a `-TAB` header with the table from typed-array columns, supplied up front and through the callback; `findIdent` on a header with alternate axes; `pickAxes` and `mapSplit` on a cube; a mapping whose `nin` and `nout` differ, the PermMap of section 8, forward and inverse, with and without output arrays, and a FrameSet read from an integral-field header with two pixel axes and three world axes, transformed and formatted at a pixel position (the fixture tree has no such header, so one is added upstream and mirrored first, as the shared fixture tree requires); `warnings()` on a header that raises one.
- **The comparison rule.** The Node tests check the binding's marshaling, not the library's arithmetic, which the Rust tests own.
  On `wasm32-unknown-unknown` the transcendental functions come from the Rust compiler's own libm, not glibc's or Apple's, so a sky projection's output can differ from a native capture in the last bit, as the macOS and Linux captures already differ from each other.
  A fixture whose mappings are linear (WinMap, ShiftMap, MatrixMap, PermMap) compares bit for bit.
  A fixture that crosses libm compares within a ULP bound named in the test beside that fixture, with the bound taken from the measured difference and recorded as one named relaxation in `PLAN.md` §6, as CLAUDE.md's comparator rules require; there is no global tolerance.
  The bad-value, axis-order and forward-or-inverse mistakes the tests exist to catch are many orders of magnitude larger than any such bound.
- **TypeScript**: `tsc --noEmit` over the layer and over the README's examples, extracted into a test file.
- **CI**: a job beside `plotter-wasm` that installs the `wasm32-unknown-unknown` target, the pinned `wasm-bindgen-cli`, `wasm-opt` and Node LTS, runs `tools/build_js.sh`, and so the Node tests and the type check; `cargo test -p ast-js` and clippy for wasm32 as the plotter has.
  CI does not run the plotter's smoke test today because it needs the CLI; this job installs it, and the plotter smoke test can join it.
- **Release**: the package has a version and a release tag of its own, separate from the crate's `starlink-ast-v*`, so a fix to the TypeScript layer or the glue ships without a crate release and npm's rule against republishing a version never blocks one.
  A job in `release.yml`, generalized as `docs/releasing.md` anticipates to take what is released from the tag, builds the package at its tag, checks the tag against `js/package.json`'s version, and runs `npm publish --provenance --access public`; the user sets up the npm account and the trusted publisher.
  `astVersion` says which AST the package wraps, and the package's README records the crate version it was built from, since it depends on the crate by path.
  The tag's form (for instance `js-v0.1.0`) follows `docs/releasing.md`'s convention and is the builder's.

### 11. Later releases

Direction, not scope, so that the first release's shape leaves room.

- **Plot.** A `Plot` class with the FrameSet role and Plot's drawing methods (`grid`, `border`, `text`, `mark`, `curve`, `polyCurve`, `gridLine`, `clip`, `boundingBox`), drawing through a JavaScript object that implements a `Grf` interface mirroring the Rust trait: `line(x, y)`, `mark(x, y, type)`, `text(text, x, y, just, upx, upy)`, `textExtent(...)`, `charHeight()`, `scales()`, `attr(attr, value, prim)`, `cap(cap, value)`, `fillPolygon(x, y)`.
  The package ships a canvas implementation; CARTA's `plot(frameSet, x1, x2, y1, y2, width, height, paddings, options)` becomes a few lines over it.
  Plot3D likewise, with the 3-D interface.
- **ASDF.** `fromYaml(text)` when YamlChan is ported, returning the same `FrameSet`; Firefly passes the YAML tree it extracts.
  Roman Build 24 and later store the WCS arrays inline, so binary blocks are not needed for them (the thread, 2026-12-01).
- **Typed properties** (approach C) generated from an attribute table, as optional TypeScript sugar over `set` and `get`.
- **Regions**, once the attribute-strings layer covers them.
- **The browser plotter page** rebuilt on the package.

## Decided by the user

- The first release is the core plus Firefly's gap list; Plot through a JavaScript drawing backend is the release after (2026-12-08).
- The npm interface must be sufficient for Firefly to replace its WCS code and FITS header parsing (2026-12-08).
- From the thread, with the consumers: generic `set`, `get`, `test` and `clear` first, typed properties later; a few types rather than a class per AST class; one `Float64Array` per axis; `NaN` for bad values in both directions; 1-based axis numbers; exceptions for failures and `NaN` for untransformable points; `free` plus `Symbol.dispose` plus weak references; an ES module with an asynchronous `init` taking a URL or bytes.
- Published to npm from this repository, with a version and a release tag of its own rather than the crate's (2026-12-08); the thread's "npm releases follow the Rust crate's releases" meant the same repository and workflow.
- This document is to be iterated with the CARTA and Firefly developers before anything is built.
- A fused transform-and-format call for the mouse readout is added only if the readout microbenchmark shows the two-call path too slow; a specialist API that exists only because of the boundary needs the demonstration first (2026-12-08).

## Calls made by Claude, not yet reviewed by the user

- The three approach picks: role classes, a thin TypeScript layer, the explicit build script.
- The FitsChan card API is in the first release, as the header parser Firefly would otherwise keep.
- `Frame.time` and `Frame.compound` join the constructors; `Mapping.diagonal` joins the mapping constructors.
- `frame(i)` returns a copy; nothing aliases.
- The error shape: `code` as the `AST__` name, `status` as the number, `messages` as the list.
- `getNumber` parses `get`'s text and so carries 15 significant digits.
- `tran`'s bad-value contract is fixed, and which Rust transform entry delivers it waits on the NaN protocol's validation (section 9, item 7).
- `putCards` accepts C's concatenated string or an array of cards.
- `warnings()` lives in `starlink-ast`, not the binding.
- Names are the C names in camelCase, without the `ast` prefix.
- `findIdent` as the name and shape of the alternate-WCS helper.
- `formatPoint`, which has no C counterpart: `format` on every axis in one call, for the mouse readout.
- An object of a class the release has no wrapper for throws a plain `Error` on read.
- `FitsTable` has no attribute methods in the first release.
- The Node tests' comparison rule: bit-exact for linear fixtures, a named per-fixture ULP bound for fixtures that cross libm, counted in `PLAN.md` §6.
- The Node tests run on Node 24; the package needs only ES modules and WebAssembly.
- `version` is the package's version and `astVersion` the AST version string.

## For review by CARTA and Firefly

Questions the two projects are best placed to answer; each changes the design if the answer is not the one assumed.

1. **Aliasing.** Does any code rely on `astGetFrame` returning the FrameSet's own Frame, so that `set` on it changes the FrameSet?
   Here `frame(i)` is a copy, and a FrameSet's Frames are changed through the FrameSet.
2. **Names.** The C names in camelCase (`findFits`, `getFitsF`, `purgeWCS`, `axAngle`) so SUN/211 applies, or JavaScript-idiomatic names (`findCard`, `getNumberCard`)?
   And within camelCase, acronyms kept upper (`purgeWCS`, `getFitsCN`) or treated as words (`purgeWcs`, `getFitsCn`)?
3. **Constructors** as static factories (`Frame.sky(...)`, `Mapping.shift(...)`), as free functions (`skyFrame(...)`), or as classes of their own?
4. **2-D sugar.** Is `tran(Float64Array[])` enough, or should the package offer `tran2(x, y)` returning `{x, y}` as CARTA's wrapper does today?
5. **Spectral and time helpers.** CARTA's `parseDateToMJD`, `convertMJD`, `formatMJDToDate` and `transformSpectralPoint` are each a `Frame.time` or `Frame.spec`, a `convert` and a `tran`, `format` or `unformat`.
   Is a worked example in the README enough, or are helpers wanted in the package?
6. **Header parsing (Firefly).** Does Firefly's header parsing need anything the FitsChan card API does not give: HISTORY and COMMENT cards, several HDUs, keywords with no WCS meaning?
   A FitsChan holds any cards; the question is whether the access pattern fits.
7. **The exchange format (Firefly).** Native text written by the Java binding on the server and read with `fromNative` in the browser: confirm this is the plan, so that it is tested as such.
8. **The table source.** Is the callback the shape Firefly wants, given the server sends the tables separately, or would a list of the tables a header needs (its `PS` keywords) so they can be fetched before `read` be more useful?
   Both can exist; the callback is C's.
9. **Package name**: `starlink-ast` or `@starlink/ast`; and the minimum Node and TypeScript versions.

## Left to the builder

- Names: the crate, the package directory, the build script (placeholders: `ast-js`, `js/`, `tools/build_js.sh`).
- wasm-bindgen mechanics: how `AstError` is constructed from Rust so that `instanceof` works (an imported type from a snippet module, or construction in the TypeScript layer from a plain error carrying the fields); how `FrameLike` and `MappingLike` arguments are downcast; how the `FrameSet` class gets the `Frame` and `Mapping` methods without hand duplication (a macro over the method list).
- The shape of `Attributes` for a standalone Mapping on the Rust side, within section 9's constraints.
- Whether `getFitsK` and 64-bit columns use `bigint`.
- Which attributes become typed properties on the classes beyond `naxes`, `nin`, `nout`, `nframe`, `base` and `current`.
- The Node test fixtures and the layout of the expected-values file.
- Whether `wasm-opt` is required or optional in the build, and a size budget check in CI.
- The order of work and the split into commits and pull requests; the plan.

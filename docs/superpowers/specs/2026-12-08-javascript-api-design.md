# JavaScript API design

Status: reviewed by CARTA and Firefly, 2026-12-10; revised 2026-12-11 with their answers; amended 2026-12-17 in §9 item 9 with the CmpFrame exception the implementation found, and 2026-12-18 in §9 item 7 with the NaN protocol's decision; built 2026-12-18 by [`docs/superpowers/plans/2026-12-14-javascript-api.md`](../plans/2026-12-14-javascript-api.md), and amended then in §5, in Constraints and in "As built" with what the build decided.
This is the proposal iterated with the CARTA and Firefly developers in [Starlink/starlink-ast-rs#12](https://github.com/Starlink/starlink-ast-rs/issues/12) and [pull request 39](https://github.com/Starlink/starlink-ast-rs/pull/39); the npm package `starlink-ast` in `js/` is built from it, and "As built" records where the build answered or departed from it.
Both projects accept the design; "Review by CARTA and Firefly" records their answers and what each changed here.
The implementation plan can now be written: the review left aliasing as drafted, neither project has a preference on names, constructor shape or the package name, and the user settled the name, the casing and the TypeScript minimum on 2026-12-11.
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
- **Objects built directly:** the Frame classes, the simple Mappings and LutMap, compound Frames and Mappings, FrameSets.
- **FrameSet operations:** frames by index, base and current, add and remove, the mapping between two frames, find a frame from a template, convert, selection of an alternate WCS by its `Ident`, and the attributes and class of any Frame read, and its attributes set, without copying the Frame or changing `Current`.
- **Axis selection:** pick axes from a frame and split a mapping, so a cube yields a 2-D sky WCS and a 1-D spectral WCS.
- **Transforms** on one `Float64Array` per axis, with optional output arrays, and single points with little overhead; invert and simplify.
- **Formatting and parsing** of axis values, and the sky geometry calls: distance, offset, offset2, angle, axAngle, axDistance, axOffset, norm, resolve, intersect.
- **Attributes by name** on every Frame, Mapping, FrameSet and FitsChan, in the C library's syntax, so the AST documentation's attribute reference applies unchanged; a test for whether an object has an attribute, and a test of an object's class that follows the class hierarchy.
- **FitsChan warnings** readable as a list.
- **Errors thrown** as an `Error` subclass carrying the AST code and messages; an untransformable point is `NaN`, never an exception.
- **Lifetime:** `free()`, `Symbol.dispose` for `using`, and cleanup of unreferenced objects through weak references.
- **Tested in Node in CI**, with the TypeScript definitions type-checked.

## Non-goals

- Plot and Plot3D, and the JavaScript drawing backend they need; the next release, sketched in "Later releases".
- Region classes, KeyMap and Table as JavaScript classes.
  A `-TAB` table map is a plain object.
- YamlChan and XmlChan as JavaScript classes, and so ASDF and STC-X; the Rust library has both, and `fromYaml` is in "Later releases".
- Typed per-attribute properties (`frame.system`); a later layer over the generic API.
  CARTA would like them eventually, for its scripting interface, and does not need them now.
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
The wrapper's C++ (`ast_wrapper.cc`, read 2026-12-11) also uses `astLutMap`, `astHasAttribute`, and `astSet` on a Frame that is not current, reached by setting `Current` and restoring it; CARTA's review named all three.

### What Firefly needs

From the thread (2026-11-24): a FitsChan read in every encoding, with `-TAB` tables supplied separately from the header; constructors for Frame, SkyFrame, SpecFrame, CmpFrame and for UnitMap, ShiftMap, ZoomMap, WinMap, MatrixMap, PermMap and compound maps, to convert between pixel-origin conventions, account for cropped or binned images, and convert between sky systems with no image; `pickAxes` and `mapSplit`, and a way to fix a pixel axis at a value; the sky geometry calls; warnings as a list; Native text as the format a server sends a WCS in; selection of an alternate WCS by `Ident`; output arrays passed in and cheap single-point calls; `NaN` both ways; `init` taking a URL or bytes; cleanup of unfreed objects through a `FinalizationRegistry`.
Firefly does not need Plot.
Since then (2026-12-08) Firefly has said it is considering dropping all its WCS and FITS header parsing code for AST, so the FitsChan card API is in scope as a header parser.

### What the Rust port has (2026-12-08)

- Every Mapping, Frame and Region class, FrameSet, Plot and Plot3D, FitsChan, FitsTable, KeyMap, Table, and the Native, MOC and STC-S channels.
  Not YamlChan or XmlChan, which have been ported since.
- `starlink_ast::attributes::Attributes`, behind the `attribute-strings` feature: `set_attributes`, `set_attribute`, `get_attribute`, `test_attribute` and `clear_attributes`, a port of the C library's per-class attribute chain, checked byte for byte against C.
  Implemented for every `Frame` (so FrameSet, Plot and Plot3D) and for FitsChan; not for a standalone Mapping, a Region or another Channel.
  `get_attribute` takes the object mutably, because a FitsChan's gets read its cards; a Frame's change nothing.
  `astHasAttribute` was left out as a function of the C API only, when the Rust API had no attributes by name; the layer has had them since and still lacks it.
  `astIsA<Class>` is ported for the three traits only (`AnyObject::as_mapping`, `as_frame`, `as_region`), and for one exact class by matching the `AnyObject` variant.
  Nothing reports that an object of one concrete class is also of the concrete class it derives from in C: a `ChebyMap` holds a `PolyMap` and a `DSBSpecFrame` a `SpecFrame`, but the library cannot say so, where `astIsAPolyMap` is true of a ChebyMap.
- `FrameSet::frame` returns a reference to a Frame of the FrameSet and `frame_mut` a mutable one that bypasses integrity; `with_integrity` changes the current Frame and remaps it, and only the current Frame.
  It is in use: the egui demo (`crates/ast-plot-demo`) applies its settings string to the Plot through `set_attributes`, and the browser plotter applies its Plot and FitsChan settings the same way, so section 4 below adds no parser.
- `AnyObject`, the closed enum a Channel read returns, with `as_frame`, `as_mapping`, `into_frame`, `into_mapping`, `from_mapping` and a public `class_name`; no mutable accessors and no `from_frame`.
  The class name of a bare `dyn Mapping` or `dyn Frame` comes from `serial::mapping_class_name` and `frame_class_name`, which give the name a dump's `Begin` line carries without dumping; both are crate-private.
- Points as one slice per axis (`Points::new`), `Mapping::transform` and `transform_into`, `BAD_VALUE` of `-f64::MAX` on output and `NaN` accepted on input; and `Mapping::transform_into_nan`, the entry of the NaN-as-bad protocol, which expects `NaN` for a bad input and writes `NaN` for a bad output, so that a compound mapping substitutes once at each end of its chain rather than at every stage.
- `AstError` with `code()`, `message()` and `context()`.
- FitsChan: `put_cards`, `put_fits`, `find_fits`, `get_fits_*`, `set_fits_*`, `del_fits`, `purge_wcs`, `retain_fits`, `card`, `set_card`, `ncard`, `read`, `write`, `put_table`, `put_tables`, `get_tables`, `set_table_source` (a `TableSource: Send` trait), and warnings as `ASTWARN` cards, as in C, and through `Channel::warnings`, the port of `astWarnings`, with the same texts as a list from `Channel::warning_texts`.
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

These three picks are Claude's; the consumers' review accepted them, and the user's is pending.

## Constraints

- wasm-bindgen exports classes, free functions, numbers, strings, typed arrays and `JsValue`; not inheritance, trait objects, Rust enums with data, or union parameter types.
  A parameter that accepts a `Frame` or a `FrameSet` is a `JsValue` the binding downcasts.
- `wasm32-unknown-unknown` has one thread.
  A JavaScript function is not `Send`; wrapping one as a `TableSource` needs an `unsafe impl Send` with a justifying comment, compiled for wasm32 only (CLAUDE.md: `unsafe` outside the shim needs justification and review).
- Every array crosses the boundary by copy: wasm-bindgen copies a `&[f64]` argument into WebAssembly memory and a `&mut [f64]` or returned `Vec<f64>` back out.
  Each such slice is allocated in WebAssembly memory for the call and freed after it.
- wasm-bindgen moves an exported class passed by value: the Rust value is taken and the JavaScript object left empty.
  Passed by reference it is borrowed for the call, and a second use of the same object during that call throws wasm-bindgen's "recursive use of an object" error.
- A JavaScript exception that propagates through WebAssembly frames skips the Rust destructors in them, so a borrow held there is never released.
  A JavaScript function called from Rust is therefore called through `js_sys::Function::call*`, which catches the exception and returns it as a `Result`.
- A Rust panic traps the instance, wasm-bindgen throws a `RuntimeError`, and the instance is unusable afterwards.
  The library has no known panics; one is a bug to report.
  The browser plotter replaces its Worker in that case, and an application may do the same.
- The module is the same whatever subset is called, since nearly the whole library links in: as built, at `opt-level` 3, it is 6.68 MB raw, 1.99 MB with gzip and 1.37 MB with brotli after `wasm-opt -Oz` (8.75 MB raw before it), and CI holds it under 7 MB.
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
js/                            # the npm package, starlink-ast (the directory name is a placeholder)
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
import init, { FitsChan, FrameSet, Frame, Mapping, AstError } from "starlink-ast";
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
- `obj.isA(className)` is `astIsA<Class>`: whether the object is of that class or of one derived from it, so `isA("SpecFrame")` is true of a DSBSpecFrame and `isA("PolyMap")` of a ChebyMap, and a caller need not know the hierarchy.
  A name that is not an AST class throws a `RangeError`, so a misspelling is not a silent `false`.
  The hierarchy is the Rust port's, which is C's with one difference: a Frame is not a Mapping.
  `isA("Mapping")` is false of a Frame, where `astIsAMapping` is true of one, and true of a FrameSet, which is both here as in C.
  So `isA` agrees with the methods an object has: whatever `isA("Mapping")` is true of can be transformed with.
  The README states the difference beside `isA`, as the ledger row for `astIsA<Class>` already does for the Rust API.
  On a FrameSet, `class` and `isA` describe the FrameSet, as in C: `class` is `"FrameSet"` and `isA("SkyFrame")` is false whatever its current Frame.
  The class of a Frame inside it is `frameSet.frameIsA(which, className)` (section 8).
- `type FrameLike = Frame | FrameSet` and `type MappingLike = Mapping | FrameSet`.
  Every parameter that takes a frame or a mapping takes the union; return types are the concrete class.
- A `FrameSet` has every `Frame` method, applied to its current Frame, and every `Mapping` method, applied to its base-to-current Mapping, as in C.
- **Ownership.** Every object is owned by the JavaScript object that holds it.
  A method that returns an object returns a new one: `frameSet.frame(i)` is a copy of the Frame, `frameSet.mapping(a, b)` a new Mapping, `mapping.simplify()` a new Mapping.
  `copy()` is the deep copy.
  Nothing aliases, so freeing one object never affects another.
  This differs from C, where `astGetFrame` returns a pointer to the FrameSet's own Frame; both projects accepted it in review, and Firefly prefers it.
- **Arguments are copied, never consumed.**
  An object passed to a method or a constructor (`addFrame`, `remapFrame`, `Mapping.series`, `Frame.compound`, `new FrameSet`, `putTable`, `putTables`, `write`, `convert`, `findFrame`, `toNative`) is borrowed for the call, and what the callee keeps is a copy.
  The caller's object is unchanged and still usable afterwards, and still the caller's to free.
  The same holds for a `FitsTable` a table-source callback returns.
  The binding therefore takes every object argument by reference; none is a by-value parameter, which wasm-bindgen would move.
  Passing one object twice to one call (`Mapping.series(m, m)`) is allowed.
- To change a FrameSet's current Frame, call `set` on the FrameSet: it applies to the current Frame and keeps the FrameSet's integrity, as `astSet` does.
- A Frame that is not current is read with `frameSet.frameAttr(which, name)` and `frameSet.frameIsA(which, className)` and changed with `frameSet.setFrameAttr(which, settings)`, none of which copies the Frame or leaves `Current` changed (section 8).
  The two reads are what the copy rule costs: in C they are done through the pointer `astGetFrame` returns.
  `setFrameAttr` is a convenience with no C counterpart.
- A Channel read returns the wrapper for the class read: `FrameSet` for a FrameSet, `Frame` for any Frame class, `Mapping` for any Mapping class.
  A Region, a Plot, a KeyMap, a Table or a Channel read from Native text throws an `Error` (not an `AstError`, since it is a limit of this release, not of AST) naming the class.

### 4. Attributes by name

On `Frame`, `Mapping`, `FrameSet` and `FitsChan`:

```ts
set(settings: string): void;              // "System=ICRS, Epoch=2020.0, Label(1)=RA"
get(name: string): string;                // astGetC's text
test(name: string): boolean;
has(name: string): boolean;               // astHasAttribute: false where get(name) would throw
clear(names: string): void;               // "Epoch, Equinox"
setAttr(name: string, value: string | number | boolean): void;   // one assignment; a number formats as JavaScript prints it
getNumber(name: string): number;          // Number(get(name)); NaN for a value that is not a number
getBoolean(name: string): boolean;        // get(name) === "1"
```

Names, syntax, accepted values, returned text and error codes and messages are the C library's, through `starlink_ast::attributes`, so the attribute reference in SUN/211 applies unchanged, including per-axis names such as `Label(2)` and `System(1)` on a CmpFrame.
Object's `ID`, `Ident`, `UseDefs` and `Class` work on everything.
`has(name)` is `astHasAttribute`, which CARTA uses to read `Equinox` from Frames that may not be SkyFrames: true when `get(name)` would return a value, and never an exception for a name.
On a `Mapping` the names are the Mapping class's own as well as those every Mapping has: `Zoom` on a ZoomMap, `LutInterp` and `LutEpsilon` on a LutMap, `IterInverse`, `NiterInverse` and `TolInverse` on a PolyMap, and the rest of section 9, item 1.
Per-axis `IsLatAxis(i)` and `IsLonAxis(i)` on a CmpFrame reach the SkyFrame that holds axis `i`, as every per-axis name does, through nested CmpFrames, permuted axes and a FrameSet whose current Frame is the CmpFrame.
On an axis that is not a sky axis the name is an error, not `"0"`: `get("IsLatAxis(1)")` on a spectral-then-sky cube throws `AST__BADAT`, in C and here alike.
So a cube's sky axes are found with `has("IsLatAxis(" + i + ")")` on each axis and then `getBoolean`, not with `get` in a bare loop, and the README's cube example does it that way.
Checked 2026-12-11 against C 9.6.0 through pyast: a SpecFrame and SkyFrame CmpFrame, the same with its axes permuted, a Frame compounded with that CmpFrame, a FrameSet over it, and a bare SpecFrame and Frame gave the same values and the same messages in both; a Node test repeats it on a cube read from a header (section 10).
`Nobject`, `ObjSize` and `RefCount` have no value in the Rust library and throw.
`getNumber` carries the 15 significant digits `astGetC` formats; a full-precision typed layer is approach C, later.
`FitsTable` has no attribute methods in this release: the Rust layer has no string chain for Table and KeyMap (`Nrow`, `Ncolumn`, `ColumnLenC(col)`, `KeyError`, `SortBy` and the rest), porting one is a work item of its own with a C probe, and `-TAB` needs none of it; the typed `nrow`, `ncolumn` and `columnNames()` cover what callers read, and the README says so.

Constructors take an options string, as the C constructors do: `Frame.sky("System=Galactic")`.

### 5. Points, transforms and bad values

Points are one `Float64Array` per axis, AST's and CARTA's layout.

```ts
tran(inputs: Float64Array[], forward = true, outputs?: Float64Array[]): Float64Array[];
tranPoint(point: ArrayLike<number>, forward = true, out?: Float64Array): number[] | Float64Array;
```

A mapping's input and output counts need not agree, and the arrays follow the direction.
A forward transform takes `nin` arrays and returns `nout`; an inverse one takes `nout` arrays and returns `nin`.
All the arrays of one call have one length, and `outputs`, when given, has the returned count at that length and is filled and returned, so a redraw loop allocates nothing in JavaScript.
`tranPoint` likewise takes `nin` numbers forward and `nout` inverse and returns the other count: a new `number[]`, or `out` filled and returned when it is given, so a readout that reuses one point allocates nothing in JavaScript.
For example `Mapping.perm([1, 2], [1, 2, -1], [z])` takes two arrays forward and returns three, the third filled with `z`, and takes three arrays inverse and returns two.
The case arises from headers, not only from constructed mappings: an integral-field image has two pixel axes and three world axes, right ascension, declination and wavelength varying across the image (`NAXIS = 2`, `WCSAXES = 3`), so the FrameSet read from it takes two pixel arrays forward and returns three, and `formatPoint` of a pixel position gives three strings.
A length or count that does not match throws a `RangeError` before anything is called.

**Bad values are `NaN` in both directions.**
A `NaN` input is a bad value and a bad output is `NaN`; `BAD_VALUE` (`-f64::MAX`) never reaches JavaScript, and no other value is ever changed.
That is the contract, and `tran` delivers it through `transform_into_nan`, as section 9 item 7 decided.
The Rust library has two entries: `transform_into`, which takes `NaN` or `BAD_VALUE` as a bad input and writes `BAD_VALUE` for a bad output, and `transform_into_nan`, the entry of its NaN-as-bad protocol, which expects `NaN` in and writes `NaN` out and which compound mappings thread through their stages so a chain substitutes once at each end.
With the first the binding makes one pass over the outputs, turning `BAD_VALUE` into `NaN`; with the second it makes none.
Each Mapping that overrides `transform_into_nan` writes one kernel, generic over the bad-value rule, that both entries call, so the two cannot disagree on a value that is not bad.

**Copies.** Inputs are copied into WebAssembly memory and outputs copied out; output arrays passed in save the allocation, not the copy.
A single point is one small copy each way, with no allocation on the JavaScript side when `out` is given.
On the WebAssembly side wasm-bindgen's slice marshaling allocates each array for the call and frees it after, in the instance's own allocator; the garbage collector never sees it.
A buffer type living in WebAssembly memory that `tran` fills in place is a later addition, if a consumer measures the copies and finds them to matter.

**The readout path.**
A viewer reports the WCS position under the pointer on every mouse move: one single-point transform and one `format` per axis, as fast as it can be done, and CARTA's wrapper has a call for exactly that.
So `tranPoint` and `format` are held to a budget: the binding does nothing per call beyond copying the point in and the result out, with no allocation in JavaScript when `out` is given, no allocation in WebAssembly memory beyond the marshaling of the two small arrays, and no validation beyond the counts, and `formatPoint(point)` formats every axis in one crossing and returns one string per axis, never a joined string, so a viewer can place each coordinate in its own part of the display and a readout is two calls into WebAssembly rather than one plus `naxes`.
A microbenchmark of the readout path, `tranPoint` then `formatPoint` through a FitsChan-read FrameSet, runs with the package's tests and its figure is recorded in `docs/perf/` as the transform benchmarks are, so a regression is visible; the first figure to beat is CARTA's Emscripten wrapper's on the same machine.
It is `js/bench/readout.mjs`, which `tools/build_js.sh --test` runs; its first record, `docs/perf/2026-12-19-js-readout.tsv`, is 5.0 microseconds per readout on an Apple M1 Ultra under Node 26, about 2.4 in `tranPoint` and 2.1 in `formatPoint`, and CARTA's figure is still to be measured.
Removing the marshaling allocations takes a scratch region kept in WebAssembly memory that the TypeScript layer writes the point into and reads the result from; like the fused call below it exists only because of the boundary, so it is built only if the microbenchmark shows the allocations matter at mouse-move rates.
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
An acronym inside a name stays in upper case (`purgeWCS`), which is the more common spelling in Node's own API (`fileURLToPath`, `randomUUID`, `isIPv4`, `readUInt32LE`, `createECDH`, against the fewer `resolveCname` and `createHmac`) and the rule the user chose (2026-12-11).
It is also C's spelling, so every name is the C function's with `ast` removed and its first letter lowered, and nothing is respelled: `purgeWCS` from `astPurgeWCS`, and `findFits` from `astFindFits`, where C writes FITS as a word.
Axis numbers and frame indices are 1-based, as in the AST documentation and the Rust API.

**Module functions.**

```ts
init, initSync, version, astVersion
fromNative(text: string): FrameSet | Frame | Mapping;
toNative(obj: FrameLike | MappingLike, options?: { comment?: boolean; full?: -1 | 0 | 1 }): string;
```

`fromNative` and `toNative` are a Native Channel over a string, the format the C library writes byte for byte; it is an exchange format between a server and the browser, and it is stable across releases of AST.
Text written by the C library reads here, which a Node test holds to with a Rubin WCS the C library wrote (section 10).
Firefly has not settled what its server sends: each WCS in the form its file stores it (FITS cards for FITS images, Native text for Rubin, gwcs YAML for ASDF once the package has `fromYaml`), or Native text for all of them.
Either way `fromNative` and a FitsChan read are both inputs, and the package treats neither as the lesser path.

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
warnings(): string[];                                    // astWarnings as a list: the most recent read or write's, in order
putTable(table: FitsTable, extname: string): void;
putTables(tables: Record<string, FitsTable>): void;
getTables(): Record<string, FitsTable>;
setTableSource(source: (extname: string, extver: number, extlevel: number) => FitsTable | null | undefined): void;
clearTableSource(): void;
```

`Card`, `Ncard`, `Encoding`, `TabOK`, `Warnings` and the other FitsChan attributes are set and read by name.
`TabOK` must be positive for `-TAB` axes to be read, as in C; the README says so beside `setTableSource`.

The table-source callback runs inside `read()`, while Rust holds the FitsChan mutably, so three rules apply and the README states them.

- **It is synchronous.**
  The tables must already be in memory; a returned Promise is not awaited, and is a `TypeError`.
- **It may throw.**
  The binding calls it through `Function::call3`, so the exception comes back to Rust as a value; the read ends with an error as it does when a Rust `TableSource` returns one, every Rust frame unwinds normally, and `read()` then throws the callback's own exception, unchanged.
  The FitsChan is usable afterwards.
  A return value that is not a `FitsTable`, `null` or `undefined` is a `TypeError` thrown the same way.
- **It must not use the FitsChan being read.**
  A call on that FitsChan from inside the callback throws wasm-bindgen's "recursive use of an object" error there; unless the callback catches it, it is the exception `read()` throws.
  The FitsChan is usable afterwards in this case too.

The `FitsTable` the callback returns is copied into the FitsChan and stays the caller's, as every argument does (section 3).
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
Frame.dsbSpec(options?: string): Frame;                                     // a DSBSpecFrame
Frame.flux(specVal?: number | null, specFrame?: FrameLike | null, options?: string): Frame;  // a FluxFrame
Frame.specFlux(spec: FrameLike, flux: FrameLike, options?: string): Frame;  // a SpecFluxFrame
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

`Frame.sky`, `Frame.spec` and `Frame.time` return a `Frame` whose `class` is `"SkyFrame"`, `"SpecFrame"` or `"TimeFrame"`.
Every Frame class but the Regions has a constructor (issue 80): `Frame.flux` takes the arguments of `astFluxFrame`, and an absent, `null` or `NaN` `specVal` is C's `AST__BAD`, the spectral position being unknown.
`specFrame`, `spec` and `flux` must be of the class the C constructor takes, and a Frame of another class is a `TypeError` naming both; a DSBSpecFrame, which C takes as the SpecFrame it is, is refused because the library's FluxFrame and SpecFluxFrame hold a plain SpecFrame.

**Mapping, and FrameSet acting on its base-to-current Mapping.**

```ts
Mapping.unit(ncoord: number): Mapping;
Mapping.shift(shifts: number[]): Mapping;
Mapping.zoom(ncoord: number, factor: number): Mapping;
Mapping.window(ina: number[], inb: number[], outa: number[], outb: number[]): Mapping;
Mapping.matrix(nin: number, nout: number, elements: number[]): Mapping;    // row-major, nout rows of nin
Mapping.diagonal(diag: number[]): Mapping;                                 // a diagonal MatrixMap
Mapping.perm(inperm: number[], outperm: number[], constants?: number[]): Mapping;
Mapping.lut(lut: ArrayLike<number>, start: number, inc: number): Mapping;       // a LutMap; LutInterp and LutEpsilon by name
Mapping.series(a: MappingLike, b: MappingLike): Mapping;  Mapping.parallel(a: MappingLike, b: MappingLike): Mapping;
nin: number;  nout: number;
invert(): void;                                                            // toggles Invert in place, as astInvert
simplify(): Mapping;
tran(inputs: Float64Array[], forward = true, outputs?: Float64Array[]): Float64Array[];
tranPoint(point: ArrayLike<number>, forward = true, out?: Float64Array): number[] | Float64Array;
mapSplit(inAxes: number[]): { outAxes: number[]; map: Mapping } | null;
rate(at: number[], ax1: number, ax2: number): number;
copy(): Mapping;
```

`Mapping.perm` keeps `astPermMap`'s rules: `inperm` has `nin` entries and `outperm` `nout`, a positive entry names an axis, a negative entry `-i` takes `constants[i - 1]`, and zero gives a bad value.
Fixing a pixel axis at a value, which Firefly asked for, is the PermMap idiom the AST guide describes, and the README carries the example: the 2-D plane at pixel `z` of a 3-D cube is `Mapping.perm([1, 2], [1, 2, -1], [z])`, which takes `(x, y)` to `(x, y, z)`, in series before the cube's mapping.
The README's example goes on to the 2-D sky FrameSet, and says which to reach for: `mapSplit` on the sky pixel axes is the first choice, and fixing the plane is the fallback for a cube whose sky axes depend on the spectral pixel axis, where `mapSplit` returns `null`.
`Mapping.lut` is `astLutMap`, which CARTA uses for its swapped-axis view.

`invert()` changes the object it is called on, where `simplify()` and `mapping()` return new ones.
On a FrameSet it swaps the base and current Frames, so inverting a cached FrameSet inverts it for everything that shares it; the README says so, and gives the two ways to go the other way without changing anything: `tran(points, false)`, or `mapping("current", "base")`.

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
frameAttr(which: number | "base" | "current", name: string): string;       // get(name) on that Frame itself; no copy, Current untouched
frameIsA(which: number | "base" | "current", className: string): boolean;  // isA on that Frame itself
setFrameAttr(which: number | "base" | "current", settings: string): void;  // set(settings) as if that Frame were current
copy(): FrameSet;
```

plus every `Frame` and `Mapping` method above.

`frameAttr` and `frameIsA` read a Frame of the FrameSet in place, for code that inspects a FrameSet rather than transforming with it: listing the `Ident`, `Domain`, `System` and `Title` of each WCS a header offers, checking whether an alternate WCS is celestial or which units it has before building a Mapping to it, or finding a Frame by `Domain` in a FrameSet read from Native text, which has no `Ident` letters.
They answer for the Frame, not the FrameSet: `fs.frameAttr("current", "Class")` is `"SkyFrame"` where `fs.get("Class")` is `"FrameSet"`.
The FrameSet is not changed, so one shared from a cache can be inspected safely.

`setFrameAttr` changes a Frame that is not current and keeps the FrameSet's integrity: its result is that of making the Frame current, calling `set`, and restoring `Current` to what it was, set or unset, and `Current` is restored when a setting fails too.
C has no call for this.
A C program either does that sequence itself, as CARTA's wrapper does to set `SkyRefIs` on its offset Frame, or calls `astSet` on the pointer from `astGetFrame`, which changes the Frame and leaves the Mappings alone.
The Rust API has both routes as C does (`set_current`, `test_current` and `clear_current` for the first, `frame_mut` for the second), so nothing is missing from the port; `setFrameAttr` is the first route written once, and nothing in the package offers the second.
`findIdent` is the helper Firefly asked for: a FitsChan read gives the primary and alternate WCS as Frames whose `Ident` is `" "`, `"A"`, `"B"`, so `fs.current = fs.findIdent("A")` selects the alternate description.

### 9. Changes the Rust side needs

Each is an addition to `starlink-ast`'s public API, with tests and a `CHANGELOG.md` entry, not a workaround in the binding.

1. **Attributes by name for a standalone Mapping.**
   `Attributes` is implemented for every `Frame` and for `FitsChan`; a `dyn Mapping` has no implementation, so `Invert`, `Report`, `Nin`, `Nout`, `IsLinear`, `IsSimple`, `TranForward`, `TranInverse` and Object's names cannot be set or read by string on a ZoomMap.
   Nor can a Mapping class's own attributes, and "attributes by name reach every attribute of every class" needs them (Firefly's review).
   Eleven Mapping classes have their own `SetAttrib` in C, and each needs its link in the chain, checked against C as the Frame classes' are: ZoomMap (`Zoom`), LutMap (`LutInterp`, `LutEpsilon`), PolyMap (`IterInverse`, `NiterInverse`, `TolInverse`), WcsMap (`NatLat`, `NatLon`, `PVi_m`, `PVMax`, `WcsAxis(lonlat)`, `WcsType`), WinMap, PcdMap (`Disco`, `PcdCen(axis)`), SphMap (`UnitRadius`, `PolarLong`), GrismMap (its `Grism*` names), MathMap (`Seed`, `SimpFI`, `SimpIF`), SplineMap and IntraMap (`IntraFlag`); the names are read from each class's `SetAttrib`, not from this list.
   The first release's constructors make three of them (ZoomMap, LutMap, WinMap), and a FitsChan or Native read returns any.
   A blanket implementation for `Mapping` cannot coexist with the one for `Frame` (a FrameSet is both), so the shape is for the builder; the chain is C's `mapping.c` and `object.c` functions, which the module already has for the Frame case, with each class's own link before them.
   The open `PLAN.md` row on `Invert` and `Report` on a Frame that is not a FrameSet is separate and stays open.
2. **Nothing for FitsChan warnings.**
   The library has them as a list already: `Channel::warning_texts` gives the texts `Channel::warnings`, the port of `astWarnings`, returns as a KeyMap, in the order they were issued.
   `warnings()` is that list, so it holds the warnings of the most recent read or write and is emptied by the next, and it is filled only when `ReportLevel` is at least 1, which is its default.
   The `ASTWARN` cards are a separate record that stays among the cards, and a caller reads them with the card API.
   An earlier draft had a new library method that collected the `ASTWARN` blocks; it was dropped on 2026-12-15, when the plan found the existing accessor.
3. **A `TableSource` from a JavaScript function.**
   In the binding crate: a wrapper holding a `js_sys::Function`, calling it with `EXTNAME`, `EXTVER` and `EXTLEVEL` and taking back a `FitsTable` or nothing, with `unsafe impl Send` justified by wasm32's single thread and compiled for wasm32 only.
   The call is `Function::call3`, whose `Result` carries a thrown exception back as a value: the wrapper keeps the exception, returns an error from `read_table` so the read ends as the library ends it, and the binding's `read` throws the kept exception once the library has returned (section 8).
   `TableSource::read_table` already returns an `AstResult`, so this needs nothing from the library.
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
   Decided 2026-12-18: the protocol stays, and each Mapping that overrides `transform_into_nan` writes one kernel, generic over the bad-value rule, that both entries call; `test_nan_kernels` holds every override to that shape, and `ast-bench`'s corpus test requires the two entries to give the same bits.
   The timing rule did not decide it: its NaN timing paid two conversion passes that a caller holding NaN, as the binding does, never makes; the figures and the reasoning are in the document's "Decision" section.
   `tran` calls `transform_into_nan` on data that already holds NaN for a bad value.
8. **Whether an object has an attribute.**
   A port gap: `astHasAttribute` is a public C function, and the ledger (`docs/audits/c-docs/ledger.tsv`) records it as `c-api-only` with the reason that Rust attributes are methods checked at compile time.
   That reason held until the attribute-strings layer was added and does not hold for it: `astSet`, `astGetC`, `astTest` and `astClear` have their `Attributes` methods and this one function was left behind.
   The addition is a method on `Attributes`, so it is behind the `attribute-strings` feature with the rest of the layer and absent from the default build; C's is a get with error reporting off that is true when the get succeeds, and the ledger row changes with it.
9. **A class tested against its ancestors.**
   A partial port: C has `astIsA<Class>` for every class, each true of that class and of every class derived from it, so `astIsAPolyMap` is true of a ChebyMap and `astIsASpecFrame` of a DSBSpecFrame.
   The ledger maps the family to `AnyObject::as_mapping`, `as_frame` and `as_region`, with a match on the variant for one class.
   That covers the three traits and exact classes; it cannot say that an object of one concrete class is of another, because here a derived class holds its parent as a field rather than extending it, and no table records the relation.
   The cases are every C class whose parent is a concrete class: ChebyMap and PolyMap, DSBSpecFrame and SpecFrame, SpecFluxFrame and CmpFrame, Plot and FrameSet, Plot3D and Plot, FitsTable, Table and KeyMap, the Stc classes and Stc.
   The addition is a public test of whether a Frame or a Mapping is of a named AST class or one derived from it, beside the class name of item 5; `isA` and `frameIsA` are this and nothing more.
   Its table is C's class hierarchy between concrete classes, and the port's traits above them: a Frame class is a `Frame` and not a `Mapping`, as the sibling traits have it and as `as_mapping` already answers, and FrameSet and the Regions are both.
   The test must agree with `as_mapping`, `as_frame` and `as_region` wherever they answer, which a test over every class holds it to.
   The one exception is a CmpFrame: the port gives it a Mapping, so `as_mapping` answers for it, but the table follows the rule for Frame classes and calls it a `Frame` and not a `Mapping`, so that a SpecFluxFrame, which is a CmpFrame in C, and the `Frame` that `Frame.compound` returns (§8) answer alike.
   It also says whether a name is an AST class at all, which is what lets the binding throw on a misspelled one.
   The ledger row for `astIsA<Class>` changes with it.
10. **Nothing for `setFrameAttr`.**
    It is not a port gap and needs no library change.
    C has no function that sets an attribute of a Frame that is not current and keeps integrity; the Rust API has C's two routes already (section 8).
    The binding's plain-Rust layer composes the first from public calls, `current_index` and `test_current`, `set_current`, `set_attributes`, then `set_current` or `clear_current` on success and on failure, with a native test that the result equals the calls made separately, on a setting that remaps (`SkyRefIs`, `System`) and on one that does not (`Label(1)`).
    `frameAttr` needs no addition either: `FrameSet::frame_mut` then `get_attribute`, the mutable borrow being the trait's signature and not a change to the Frame.

Nothing else: the Rust API has every operation in section 8 (`Frame::convert_to` takes both frames mutably, as C does, which the binding borrows accordingly).
If the builder finds one missing, it is added to `starlink-ast`.

### 10. Testing and CI

- **Native Rust tests** of the binding crate's plain-Rust layer: bad-value to `NaN` conversion, class dispatch from `AnyObject` to wrapper, `putCards` from a string and from an array, warnings collection, PermMap constants, output-array shape checks, and that an object passed as an argument is unchanged by the call.
- **Node tests** over the built package, run by `node --test` on Node 24, the tested minimum and the first with `Symbol.dispose` and `using` built in, and on Node 26, which Firefly's CI builds and tests with (the package itself needs only ES modules, WebAssembly and, for automatic cleanup, a `FinalizationRegistry`): a FITS header fixture from `crates/starlink-ast/tests/fixtures/` read and transformed, its values compared with values the Rust library produced natively, committed beside the test and regenerated by a Rust test that fails on drift; a FITS to FrameSet to Native to FrameSet to FITS round trip; an unreadable header throwing an `AstError` with the C library's code; `NaN` in and out; `free`, `using` and use after free; a `-TAB` header with the table from typed-array columns, supplied up front and through the callback; `findIdent` on a header with alternate axes; `pickAxes` and `mapSplit` on a cube; a mapping whose `nin` and `nout` differ, the PermMap of section 8, forward and inverse, with and without output arrays, and a FrameSet read from an integral-field header with two pixel axes and three world axes, transformed and formatted at a pixel position (the fixture tree has no such header, so one is added upstream and mirrored first, as the shared fixture tree requires); `warnings()` on a header that raises one.
  From the review: a Native file the C library wrote, read with `fromNative` and transformed, the Rubin WCS `crates/starlink-ast/tests/fixtures/wcsconv/inputs/lsst.ast` (a gnomonic projection with a PolyMap distortion), which backs section 8's statement that C-written Native text reads here; a table-source callback that throws, after which `read()` has thrown that same exception and the FitsChan reads again with a working callback; a callback that calls the FitsChan being read, likewise; every method that takes an object, called and then the argument used and freed, and `Mapping.series(m, m)`; `isA` up the hierarchy (a DSBSpecFrame read from a header is a `SpecFrame` and a `Frame`, and not a `Mapping`; a FrameSet is a `Frame` and a `Mapping`), false across it, and throwing for a name that is no class; `class` and `isA` on a FrameSet against `frameAttr("current", "Class")` and `frameIsA`; `frameAttr` on every Frame of a header with alternate axes, with `current` unchanged after; `has`, then `IsLatAxis(i)` and `IsLonAxis(i)`, on each axis of a cube's CmpFrame, and `get` of either on the spectral axis throwing `AST__BADAT`; `setFrameAttr` against the three calls it replaces, and `current` restored when a setting throws; `has` for a name the object has, one it lacks (`Equinox` on a basic Frame) and a misspelled one; a ZoomMap's `Zoom` and a LutMap's `LutInterp` set and read by name; `Mapping.lut` forward and inverse; `tranPoint` with `out`, which is the array returned.
- **The comparison rule.** The Node tests check the binding's marshaling, not the library's arithmetic, which the Rust tests own.
  On `wasm32-unknown-unknown` the transcendental functions come from the Rust compiler's own libm, not glibc's or Apple's, so a sky projection's output can differ from a native capture in the last bit, as the macOS and Linux captures already differ from each other.
  A fixture whose mappings are linear (WinMap, ShiftMap, MatrixMap, PermMap) compares bit for bit.
  A fixture that crosses libm compares within a ULP bound named in the test beside that fixture, with the bound taken from the measured difference and recorded as one named relaxation in `PLAN.md` §6, as CLAUDE.md's comparator rules require; there is no global tolerance.
  The bad-value, axis-order and forward-or-inverse mistakes the tests exist to catch are many orders of magnitude larger than any such bound.
- **TypeScript**: `tsc --noEmit` over the layer and over the README's examples, extracted into a test file, with TypeScript 6.0, the minimum, and with the current release.
  TypeScript 6.0 is what CARTA builds with (`^6.0.3`); Firefly is plain JavaScript, so nothing older has a user, and 6.0 has what the definitions want: `using` and `Symbol.dispose`, and typed arrays generic over their buffer.
  The package's `package.json` states the minimum, and the check against 6.0 is what keeps a newer type feature out of the published definitions by accident.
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
  Designed, with the plotter below, in [`2026-12-19-js-plot-design.md`](2026-12-19-js-plot-design.md).
- **ASDF.** `fromYaml(text)` over the library's YamlChan, returning the same `FrameSet`; Firefly passes the YAML tree it extracts.
  YAML text with every array inline is enough for Firefly, whose server can inline the arrays, and Roman Build 24 and later store the WCS arrays inline (the thread, 2026-12-01), so `fromYaml` of inline text comes first.
  Binary blocks are for a client that reads ASDF files in the browser with no server, and follow if one asks.
- **The tables a header needs.** A FitsChan method listing the `-TAB` extensions its header names (the `PSi_0` keywords), for a caller that fetches tables asynchronously and must have them before `read`.
  Firefly called it a nice addition beside the callback, not a replacement, and has its tables in memory, so it waits for a caller that needs it; it would be a library method, since it reads the header as `read` does.
- **Typed properties** (approach C) generated from an attribute table, as optional TypeScript sugar over `set` and `get`.
  CARTA wants them eventually, since its scripting interface exposes AST to its users.
- **Regions**, once the attribute-strings layer covers them.
- **The browser plotter page** rebuilt on the package.

## Decided by the user

- The first release is the core plus Firefly's gap list; Plot through a JavaScript drawing backend is the release after (2026-12-08).
- The npm interface must be sufficient for Firefly to replace its WCS code and FITS header parsing (2026-12-08).
- From the thread, with the consumers: generic `set`, `get`, `test` and `clear` first, typed properties later; a few types rather than a class per AST class; one `Float64Array` per axis; `NaN` for bad values in both directions; 1-based axis numbers; exceptions for failures and `NaN` for untransformable points; `free` plus `Symbol.dispose` plus weak references; an ES module with an asynchronous `init` taking a URL or bytes.
- Published to npm from this repository, with a version and a release tag of its own rather than the crate's (2026-12-08); the thread's "npm releases follow the Rust crate's releases" meant the same repository and workflow.
- This document is to be iterated with the CARTA and Firefly developers before anything is built; they reviewed it on 2026-12-10 ("Review by CARTA and Firefly").
- `isA` follows the Rust port, where a Frame is not a Mapping, and not C's `astIsAMapping` (2026-12-11).
- The package is `starlink-ast`, unscoped: less confusing than claiming a whole `@starlink` scope (2026-12-11).
  The name was unclaimed on npm on that date.
- Acronym casing follows the scheme most prevalent in Node, which keeps acronyms in upper case; so `purgeWCS`, C's own spelling (2026-12-11).
- The minimum TypeScript version is one that does not unduly constrain rich types, given that neither consumer needs an old one (2026-12-11); Claude's pick under that is 6.0.
- A fused transform-and-format call for the mouse readout is added only if the readout microbenchmark shows the two-call path too slow; a specialist API that exists only because of the boundary needs the demonstration first (2026-12-08).

## Calls made by Claude, not yet reviewed by the user

- The three approach picks: role classes, a thin TypeScript layer, the explicit build script.
- The FitsChan card API is in the first release, as the header parser Firefly would otherwise keep.
- `Frame.time` and `Frame.compound` join the constructors; `Mapping.diagonal` joins the mapping constructors.
- `dsbSpec` and `specFlux` as the names of the DSBSpecFrame and SpecFluxFrame constructors; `flux` and its arguments are as issue 80 proposed them.
- `frame(i)` returns a copy; nothing aliases (accepted by both projects in review).
- The error shape: `code` as the `AST__` name, `status` as the number, `messages` as the list.
- `getNumber` parses `get`'s text and so carries 15 significant digits.
- `tran`'s bad-value contract is fixed, and which Rust transform entry delivers it waits on the NaN protocol's validation (section 9, item 7).
- `putCards` accepts C's concatenated string or an array of cards.
- `warnings()` is `astWarnings` as a list, from the library's `Channel::warning_texts`; the binding adds nothing (the user confirmed this on 2026-12-15).
- Names are the C names in camelCase, without the `ast` prefix.
- `findIdent` as the name and shape of the alternate-WCS helper.
- `formatPoint`, which has no C counterpart: `format` on every axis in one call, for the mouse readout.
- An object of a class the release has no wrapper for throws a plain `Error` on read.
- `FitsTable` has no attribute methods in the first release.
- The Node tests' comparison rule: bit-exact for linear fixtures, a named per-fixture ULP bound for fixtures that cross libm, counted in `PLAN.md` §6.
- The Node tests run on Node 24 and Node 26; the package needs only ES modules and WebAssembly.
- `version` is the package's version and `astVersion` the AST version string.

From the review of 2026-12-10, each a response to a reviewer's point and none yet seen by the user:

- `isA` and `class` on a FrameSet describe the FrameSet, as in C, and `frameIsA(which, className)` tests a Frame inside it.
  Firefly asked for `isA` on a FrameSet to test its current Frame; that would make `isA` disagree with `class` and with `astIsA<Class>`, so the current Frame gets the explicit call instead.
- `isA` throws a `RangeError` for a name that is not an AST class.
- `frameAttr` rather than a read-only view from `frame(i)`: a view would be a second JavaScript object on one AST object, which the anti-goals rule out.
- `setFrameAttr` keeps integrity, as switching `Current` does; it is not C's `astSet` on the Frame pointer.
  CARTA asked for the switch without the switching, and its wrapper sets `SkyRefIs` that way.
  It is composed in the binding from public Rust calls, with no library method, since C has no such function to port.
- TypeScript 6.0 as the minimum.
- No `frameHas`, `frameTest` or `frameClear`; `frameIsA` and `frameAttr` cover the uses the reviewers gave.
- `has(name)` as the name of `astHasAttribute`, beside `get`, `test` and `clear`.
- Arguments are copied and never consumed.
- A throwing table-source callback's exception is what `read()` throws, unchanged, rather than an `AstError` wrapping it; a callback that returns a Promise is a `TypeError`.
- `tranPoint` takes an optional `out` and returns it; the readout budget is restated to count wasm-bindgen's marshaling allocations, and a scratch region that would remove them waits on the microbenchmark, by the same rule as the fused call.
- `Mapping.lut` takes no options string, as the other Mapping constructors take none; `LutInterp` is set by name.
- A list of the tables a header needs is a later addition, not part of the first release.
- The C-written Native fixture is the Rubin WCS already in the fixture tree, `wcsconv/inputs/lsst.ast`.

## Review by CARTA and Firefly

The two projects reviewed the draft of 2026-12-08 in pull request 39 on 2026-12-10: Firefly (tgoldina) answered each question and added technical points and gaps; CARTA (veggiesaurus) said the design looks good, that nearly all of its wrapper maps onto it, and listed four gaps.
Each question is given with its answer and what the answer did to this document.

1. **Aliasing.** Does any code rely on `astGetFrame` returning the FrameSet's own Frame, so that `set` on it changes the FrameSet?
   Firefly: a copy is fine and preferred, since its Redux state is copied and discarded constantly and with nothing shared, freeing a cached object cannot break one held elsewhere; it wants `isA` and a way to read a Frame without copying it.
   CARTA: no objection; it wants to set attributes on a non-current Frame without switching `Current`.
   Kept as drafted; `isA`, `frameIsA`, `frameAttr` and `setFrameAttr` added (sections 3 and 8).
2. **Names.** The C names in camelCase, or JavaScript-idiomatic names; acronyms upper case or as words?
   Firefly: no preference.
   Kept as drafted (C names, `purgeWCS`); the user confirmed the casing.
3. **Constructors** as static factories, free functions, or classes of their own?
   Firefly: no preference.
   Kept as drafted (static factories).
4. **2-D sugar.** Is `tran(Float64Array[])` enough, or a `tran2(x, y)` returning `{x, y}`?
   Firefly: not needed; `tran` with output arrays lets its overlay and grid loops reuse buffers, which a `tran2` returning new arrays would not.
   No `tran2`.
5. **Spectral and time helpers** in the package, or README examples?
   Firefly: README examples are enough, and asked for one that changes a cube's spectral system and unit with `set` on the FrameSet, say frequency to wavelength in µm.
   No helpers; the README carries that example, type-checked with the others.
6. **Header parsing (Firefly).** Does it need more than the FitsChan card API?
   Firefly: the card API fits; each HDU gets its own FitsChan, and keywords inherited from the primary header are merged in its adapter before the cards are loaded.
   Nothing added.
7. **The exchange format (Firefly).** Native text from the server, read with `fromNative`?
   Firefly: not settled; either each WCS in the form its file stores it (FITS cards, Native text for Rubin, gwcs YAML for ASDF once the package has `fromYaml`) or Native text for all, and Native text is an input either way.
   It asked for a Node test of a C-written Native file such as a Rubin `SkyWcs`.
   Section 8 no longer calls Native text the one exchange format, and the test is in section 10.
8. **The table source.** The callback, or a list of the tables a header needs?
   Firefly: the callback is the shape it wants, its tables being in memory before `read`; a list would be a nice addition for callers that fetch asynchronously, not a replacement.
   The callback stays, with its rules written down (section 8); the list is in "Later releases".
9. **Package name, and the minimum Node and TypeScript versions.**
   Firefly: no preference on the name; its CI runs Node 26, with Jest 30 and webpack 5, which picks the `.wasm` up through `new URL(..., import.meta.url)`; it is plain JavaScript, so any TypeScript minimum suits it.
   Node 24 stays the tested minimum and Node 26 joins it, which is also CARTA's `engines` range (`^24.15.0 || >=26.0.0`); the user chose `starlink-ast`, and TypeScript 6.0 is the minimum.

**Firefly's technical points.**

- A table-source callback that throws inside `read()` would, propagating through the WebAssembly frames, skip the Rust destructors and leave the FitsChan borrowed for good.
  Correct; the callback is called through `Function::call3`, and the same route covers a callback that uses the FitsChan being read (Constraints; sections 8 and 9, item 3).
- Section 9, item 1 listed only the names every Mapping has; class-specific ones such as `Zoom` and `IterInverse` need a chain too.
  Correct; item 1 now names the eleven Mapping classes that have their own.
- wasm-bindgen's slice marshaling allocates in WebAssembly memory on every `tranPoint`, so "no allocation" did not hold as written, and an optional output array would help.
  Correct on the first; `out` is added, which removes the JavaScript allocation.
  It does not remove the WebAssembly one, since a `&mut [f64]` is marshaled as a `&[f64]` is, so the budget is restated to say what is allocated, and the scratch region that would remove it waits on the microbenchmark (section 5).

**Firefly's gaps and smaller points.**

- `isA`, with a FrameSet's `isA` testing its current Frame: `isA` added, following the hierarchy; on a FrameSet it describes the FrameSet, as `class` does and as C does, and `frameIsA` tests a Frame inside it (section 3).
- Per-axis `IsLatAxis(i)` and `IsLonAxis(i)` through a CmpFrame: they reach through, and agree with C, but are an error on an axis that is not a sky axis, so the loop uses `has` first (sections 4 and 10).
- Reading a non-current Frame without a copy or a change of `Current`: `frameAttr` (section 8).
  The review said `FrameSet::frame` makes it free; it does, through `frame_mut`, since `get_attribute` borrows mutably (section 9, item 10).
- Whether arguments are copied or consumed: copied, stated as a rule (section 3).
- `invert()` on a shared FrameSet: the README line is in section 8.
- The plane-fixing example carried on to the 2-D sky FrameSet, with `mapSplit` as the first choice: section 8.
- `fromYaml` of YAML with every array inline is enough for Firefly: "Later releases".

**CARTA's gaps.**

- A LutMap constructor, used for its swapped-axis view: `Mapping.lut` (section 8).
- An equivalent of `astHasAttribute`, to read `Equinox` on Frames that may not be SkyFrames: `has(name)`, which closes a gap in the port's attribute layer (section 4; section 9, item 8).
- Setting attributes on a non-current Frame without switching `Current` and back: `setFrameAttr` (section 8; section 9, item 10).
- Typed properties, eventually, for its scripting interface; not a blocker: still a later release, with the reason recorded.

## Left to the builder

- Names: the crate, the package directory, the build script (placeholders: `ast-js`, `js/`, `tools/build_js.sh`); the package's name is settled.
- wasm-bindgen mechanics: how `AstError` is constructed from Rust so that `instanceof` works (an imported type from a snippet module, or construction in the TypeScript layer from a plain error carrying the fields); how `FrameLike` and `MappingLike` arguments are downcast; how the `FrameSet` class gets the `Frame` and `Mapping` methods without hand duplication (a macro over the method list).
- The shape of `Attributes` for a standalone Mapping on the Rust side, within section 9's constraints.
- Whether `getFitsK` and 64-bit columns use `bigint`.
- Which attributes become typed properties on the classes beyond `naxes`, `nin`, `nout`, `nframe`, `base` and `current`.
- The Node test fixtures and the layout of the expected-values file.
- How the library exposes the class hierarchy and the has-attribute test (section 9, items 8 and 9).
- The `AstError` code `read_table` returns for a callback that threw; the caller never sees it, since `read()` throws the callback's exception.
- Whether `wasm-opt` is required or optional in the build, and a size budget check in CI.
- The order of work and the split into commits and pull requests; the plan.

## As built

The plan [`docs/superpowers/plans/2026-12-14-javascript-api.md`](../plans/2026-12-14-javascript-api.md) built the package in four stages, landed 2026-12-17 and 2026-12-18; its ledger's rulings are summarized here where they answer "Left to the builder" or depart from the text above.

Answers to "Left to the builder":

- The names are the placeholders: `crates/ast-js`, `js/`, `tools/build_js.sh`.
- `AstError` is a class of the TypeScript layer, which `init` hands to the WebAssembly side, so the error a library failure throws is an `AstError` that `instanceof` recognizes; misuse throws JavaScript's own `RangeError` and `TypeError`.
- A Frame, Mapping or FrameSet argument is taken by a hidden method of each class that returns a copy of it as a Frame or as a Mapping; a FrameSet has both, so it is accepted wherever either is, and any other value is a `TypeError`.
- The FrameSet class has the Frame and Mapping methods through macros over the method lists, which Frame and Mapping use too, so each method is written once.
- `getFitsK`, `setFitsK` and 64-bit table columns (`BigInt64Array`) use `bigint`.
- The typed properties are `naxes`, `nin`, `nout`, `nframe`, `base` and `current`, `class` on every class, and a FitsTable's `nrow` and `ncolumn`.
- The Node tests read four fixtures: a linear pixel shear, a TAN header with a CD matrix, the LSST Native FrameSet (`serialisation/lsst.ast`, the FrameSet of section 10's `wcsconv/inputs/lsst.ast` in the form C writes with comments), and an integral-field header (`ifu.head`, two pixel axes and three world axes) added to the fixture tree.
  Their expected values are in `js/test/expected/`, one JSON file each, written by `crates/ast-js/tests/expected_values.rs` from the Rust library, which also fails when the committed values stop being the library's; the tolerance is 0 ULP, measured on macOS aarch64.
- The class hierarchy and the has-attribute test are `classes::class_is_a`, `AnyObject::is_a` and `Attributes::has_attribute` in the library.
- `read_table` returns `AST__INTER` for a callback that threw, and `read()` throws the callback's exception.
- `wasm-opt` is optional in a local build and required in CI and in the release, from binaryen `version_134.a`, which `tools/install_binaryen.sh` downloads and checks against a recorded SHA-256 and `--require-wasm-opt` requires; `--check-size` holds the optimized module under 7 MB, set from the 6.68 MB it measured, rather than the plan's 4.5 MB, which no build at `opt-level` 3 meets (`opt-level` "z" with names stripped gives 5.48 MB, at a cost to transform speed).

Departures from the surface of section 8, each wider than the text or forced by the toolchain:

- `astVersion` is a function, `astVersion()`: wasm-bindgen exports no string constants, and the module's top level runs before `init`.
- A parameter that takes a list of numbers is typed `ArrayLike<number>` where section 8 writes `number[]`, since the glue copies any array-like, so a `Float64Array` point is accepted too.
- `simplify()` and `copy()` return the class they are called on, so `FrameSet.simplify()` returns a FrameSet, as section 3's rule on return types gives.
- `class` is on every class and `isA` on Frame, Mapping and FrameSet; a FitsChan and a FitsTable have `class` alone.
- The package exports its `.wasm` file as `starlink-ast/wasm`, which Node finds with `import.meta.resolve` and reads, since Node's `fetch` cannot read a file and `init()` with no argument fails there; it works as section 8 has it in browsers and bundlers.
- A method called on a freed object throws wasm-bindgen's plain `Error`, where section 8 lists a freed object among the misuse that is a `TypeError`: the glue throws it before any of the package's code runs.
  A freed object passed as an argument is a `TypeError` naming the parameter, as section 8 has it.
- A FrameSet passed as the `to` of `convert` or the `template` of `findFrame` is a copy, so its Base and Current stay as they were, where C would change them; the FrameSet the method is called on changes as in C.
- The README's examples are type-checked (`tools/build_js.sh --typecheck`) with TypeScript 6.0 and the current release, and its record of the crate version it was built from is held to the crate's `Cargo.toml` by the build.

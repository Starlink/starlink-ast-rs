# Plot3D and Grf3d design

Status: approved by the user 2026-11-29.
Stage 0 (a CmpFrame as a Mapping) done 2026-11-29 on `u/timj/plot3d-0-cmpframe-mapping`, commits `82f7cdf4..HEAD` of that branch.
Stage 1 (`Plot3D` as an object) done 2026-11-29 on `u/timj/plot3d`, the commits after `2aa49531` up to and including `Record Plot3D stage 1 as done`; stage 2 (`Grf3d` and `LogGrf3d`) done 2026-11-30 on `u/timj/plot3d`, the commits from `Plan Plot3D stage 2: the Grf3d trait and LogGrf3d` up to and including `Record Plot3D stage 2 as done`; stage 3 (drawing) done 2026-11-30 on `u/timj/plot3d`, the commits from `Plan Plot3D stage 3: drawing through the faces` up to and including `Record Plot3D stage 3 as done`; stage 4 (scene, camera, projector and SVG) done 2026-11-30 on `u/timj/plot3d`, the commits from `Add the 3-D camera and window ported from the C logging backend` up to and including `Record Plot3D stage 4 as done`; stage 5 (egui 3-D mode) done 2026-11-30 on `u/timj/plot3d`, the commits from `Add an orbit model for the 3-D camera` up to and including `Record Plot3D stage 5 as done`, the by-eye check pending the user's run; stage 6 (browser plotter 3-D mode) done 2026-11-30 on `u/timj/plot3d`, the commits from `Plot a 3-D FITS header as a Plot3D in the browser binding` up to and including `Record Plot3D stage 6 as done`, the by-eye check of the turning and the smoke test pending the user's run, so all six stages are done and the WebGL page remains.
The first draft (2026-11-22) predates the C oracle and the sync to Starlink/ast `4029b011`; this revision replaces it.
Plans: stage 0 `../plans/2026-11-29-plot3d-stage0-cmpframe-mapping.md`, stage 1 `../plans/2026-11-22-plot3d-stage1-object.md` (revised 2026-11-29); later stages get a plan each as they begin.
Ticket: not yet created; one ticket, one stacked PR per stage, as the Plot work did.
Parent designs: [`2026-04-20-rust-port-design.md`](2026-04-20-rust-port-design.md) (delivery step 10) and [`2026-10-30-plot-design.md`](2026-10-30-plot-design.md), which deferred Plot3D to this ticket ("Plot3D later, oracle first").
Related: [`2026-11-21-wasm-fits-plotter-design.md`](2026-11-21-wasm-fits-plotter-design.md) (the page this design extends), [Starlink/starlink-ast-rs#12](https://github.com/Starlink/starlink-ast-rs/issues/12), Starlink/ast PR 112 (the C oracle), [`docs/issues/frame-in-a-mapping-slot.md`](../../issues/frame-in-a-mapping-slot.md) (the decision stage 0 revises), and the `PLAN.md` port-gap row "FrameSet mapping through a CmpFrame holding a Region".

## Intent

Port the C `Plot3D` class, which draws an annotated coordinate grid around a 3D box, and give it a 3D drawing-backend interface that a third party can implement.

The driver is issue #12.
CARTA (CARTAvis) builds the C library with Emscripten today and wants to switch to the Rust WebAssembly build; its developers asked for Plot3D as well as Plot before they can.
CARTA does not draw 3D grids yet: its `wasm_src/ast_wrapper/grf_debug.cc` stubs out every `astG3D*` function, so Plot3D is for a 3D view it has still to build, most likely rendered with WebGL by CARTA itself.

A human must be able to check by eye that Plot3D draws correctly, independently of call logs and of CARTA.
So the crate also renders 3D grids itself: to SVG, in the egui demo, and in the browser plotter page, where a 3D grid can be turned with the mouse.

## Goals

- A Rust-native `Grf3d` trait: the interface between `Plot3D` and a 3D drawing backend, at the granularity of C's `grf3d.h`.
- `LogGrf3d`, writing the same call log as the C library's 3D logging backend `grf3d_log.c`, byte for byte, as the oracle.
- A `CmpFrame` that acts as a Mapping when it holds a Region, as C's does, so that a Plot3D over a Region builds, writes and reads as C's, closing the `PLAN.md` port-gap row and the exclusions that rest on it.
- `Plot3D` with its attributes, Native save and load byte for byte with C, its FrameSet overrides, and its drawing methods `draw_grid`, `draw_border`, `draw_text` and `draw_mark`, through a `Draw3d` trait.
- Tick values given to a `Plot` from outside, which the Plot work deferred to this ticket: C's `astSetTickValues` is protected and Plot3D's `Grid` is its only caller, so it is a crate-private method of `Plot`, not public API.
- A recorded 3D scene and a camera projector, so that one Plot3D drawing can be rendered through any 2D `Grf` from any viewpoint.
- SVG output of a 3D grid at a fixed viewpoint.
- A 3D mode in the egui demo, with the view rotated by the mouse.
- A 3D mode in the browser plotter page (`web/plotter/`, `crates/ast-plotter-wasm`): given a FITS header whose FrameSet is 3D, it draws a Plot3D and turns it as the mouse drags, by re-projecting the recorded scene.
- Every output checked against the C oracle in `fixtures/plot3d/`: the 28 Native dumps byte for byte, the 28 call logs byte for byte, and the five fixed-camera SVGs element for element.
- Plot3D's attributes through the attribute-string layer (`starlink_ast::attributes`), including `Norm`, `RootCorner`, axis 3 and the `_XY`, `_XZ` and `_YZ` plane suffixes, because the page and issue #12's JavaScript API set Plot options as strings.
- The Plot3D parts of the C tests already ported land with their stage: the seven `testloaderhardening` cases in `HARDENING_EXCLUDED`, the Plot3D cases of `testcast.c` and `testcorruptinput.c`, the 27 dumps `every_class_name_matches_the_class_its_dump_names` lists as expected-unread, and `testplot3d.c`'s two tests through `LogGrf3d`.

## Non-goals

- A WebGL view of the recorded scene.
  It comes after this ticket, as its own design; "The WebGL follow-on" below fixes only what this work leaves for it.
- Issue #12's JavaScript API, including a JavaScript-supplied `Grf3d`.
- The C-ABI side: `astPlot3D`, the link-time `astG3D*` symbols, and a `CGrf3d` adapter in `starlink-ast-capi`.
  `starlink-ast-capi` has no `astPlot` yet either.
- PLplot, PGPLOT or VTK backends.
- Stroke-font (Hershey) text projected through the camera, as `grf3d_pgplot.c` draws it.
  It can be added later as an option of the projector without changing anything else.
- `testplotcopy.c`, which checks the graphics context and needs the C API.
- A plain Frame (one that is not a CmpFrame, Region or FrameSet) acting as a Mapping.
  C accepts one in a Mapping slot; the port keeps refusing it (below).

## Anti-goals

- A camera in the `Grf3d` trait, or anything in Plot3D's output that depends on the viewpoint.
  C's `grf3d.h` has no camera; the camera belongs to the backend.
  GAIA's VTK backend (`applications/gaia/gaia3d/generic/Grf3dVtk.C`) adds 3D lines and 3D vector text to a VTK scene and lets VTK own the camera, measuring text in the text's own plane; CARTA with WebGL would work the same way.
  A trait that needed a camera would rule both out.
- Collapsing Plot3D's overrides of Plot's methods into a central `match` (CLAUDE.md, "Before porting a class"; hazard H1).
- A GUI or font crate becoming a dependency of `starlink-ast`.
- Text placement that differs from C because the trait or a backend changed precision: `grf3d.h` is `float` throughout, as `grf.h` is.
- A tolerance in the comparison of call logs or Native dumps.
  Both are byte for byte; only the SVG comparison has a stated tolerance, for a stated reason.
- A Plot3D method that exists only to report that C refuses it.

## Background

### How C builds Plot3D

`plot3d.c` (8.8k lines) is a Plot subclass.
It holds three ordinary 2D Plots, one per face of the 3D box (`plotxy`, `plotxz`, `plotyz`).
On each it registers its own 2D graphics functions (`Plot3DAttr`, `Plot3DCap`, `Plot3DFlush`, `Plot3DLine`, `Plot3DMark`, `Plot3DQch`, `Plot3DScales`, `Plot3DText`, `Plot3DTxExt`), which turn each 2D call on a face into a 3D `astG3D*` call on that face's plane, with the plane carried in the Grf context KeyMap.
Plot attributes set on the Plot3D are forwarded to the three inner Plots by macros, and a per-axis attribute for axis 1, 2 or 3 is forwarded to the two inner Plots that have that axis, at the right inner axis index.

Its vtab overrides of Plot are `Grid`, `Text`, `SetTickValues`, `PolyCurve`, `Border`, `BoundingBox`, `GetGrfContext`, `GrfPop`, `GrfPush`, `GrfSet`, `GridLine`, `Mark`, `Curve`, `GenCurve` and `Clip`.
Of these, `BoundingBox`, `Clip`, `Curve`, `GenCurve`, `GridLine`, `PolyCurve`, `SetTickValues` and the four Grf-registration methods report an error on a Plot3D (the class prologue, "Functions"; `plot3d.c:6060` for `SetTickValues`).
`Grid` itself calls `astSetTickValues` on the inner Plots, so it is Plot's implementation that runs, never Plot3D's.
It also overrides `Transform`, FrameSet's `SetCurrent`, `ClearCurrent` and `RemoveFrame`, and the attribute and `Equal` methods.

Its Native dump adds `Norm`, `RootCn`, the axis bookkeeping (`AxPlX1` … `AxInZ2`), `BasePl`, the three inner Plots as nested objects `PlotXY`, `PlotXZ` and `PlotYZ`, and `PixFrm`.

`grf3d.h` declares eight functions: `astG3DAttr`, `astG3DCap`, `astG3DFlush`, `astG3DLine`, `astG3DMark`, `astG3DQch`, `astG3DText` and `astG3DTxExt`.
Text and markers take a reference point, a justification, an up vector and a normal vector defining their plane; `astG3DTxExt` returns the text's 3D bounding box and the left end of its baseline.
The camera is not part of it: `grf3d_pgplot.c` and `grf3d_plplot.c` each keep their own.

### The C oracle

Starlink/ast PR 112 (in the pin since the sync to `4029b011`) added the 3D oracle, planned in `reference/starlink-ast/docs/superpowers/plans/2026-11-22-grf3d-log.md`:

- `src/grf3d_log.c` and `grf3d_log.h`: a `grf3d` backend with no external dependencies that logs every call, one line per call with `grf_log.c`'s number formats, and measures text in the text's own plane with `grf_log.c`'s character model (4 mm times the text `Size`, a 0.6 width factor, descender and padding) converted to world units by one scale, millimeters per world unit (`astGrf3DLogSetScale`, default 200, so a unit cube matches `grf_log.c`'s 200 mm page).
  The text axes come from the up and normal vectors with no camera (`TextAxes`); a zero normal or an up vector parallel to the normal is `AST__GRFER`.
  It can also draw an SVG through a camera: `astGrf3DLogSetCamera` (eye, target, up, screen distance; zero for orthographic), `astGrf3DLogFitWindow` (the window the projected box fills, with a 5 per cent margin) and `astGrf3DLogAutoCamera` (a view from slightly off a corner, seven box sizes away, Z up, the screen through the box's center), ported from `grf3d_plplot.c`.
  Lines and markers are projected point by point and rounded to integer pixels; text is drawn as `grf3d_plplot.c` draws it, as a 2D `<text>` at the projected reference point, rotated to the projected baseline in whole degrees, with the font size `grf_log.c`'s 14 pixels scaled by the projected character height, after `FlipTextAxes` turns text seen from behind or upside down to read normally and swaps the justification to match.
  Elements are written in call order with no depth sorting.
- `ast_tester/testgrf3dlog.c`: a unit test of the module, with the exact log line of each function, the `astG3DTxExt` corners for the justifications and vectors it tries, and the camera's projections.
- `ast_tester/testplot3dlog.c`: builds a Plot3D from a Native dump or a FITS header, checks a checkdump round trip, writes the dump, and performs actions (`grid`, `border`, `outline`, `refused`, `text`, `mark`, `set`, `clear`, `setcurrent`, `clearcurrent`, `removeframe`), each preceded by an `ACTION` line in the log.
- `ast_tester/fixtures/plot3d/`: 28 cases in `cases.txt`, each with a reference log and dump, and five with a reference SVG at a fixed camera: `test1`; `rootcorner0` to `rootcorner7`; `norm`; `planes`; `ignored`; `ticks`; `ticks_interior`; `cube` (a FrameSet read from `wcsconv/inputs/skyspec3d.head`); `setcurrent`; `removeframe`; `bigbox` (a 0 to 100 box with 2 mm per world unit); `border`; `markers`; `refused`; `outline` (a 3D Box's outline on a Plot3D over a plain Frame); `region_plot` (a Plot3D built over a Box); `svg_ortho`, `svg_persp`, `svg_noerase`, `svg_rootcorner5` and `svg_behind`.
  The C tests compare the logs and dumps and check only that the SVGs are well formed.

The whole tree is mirrored into `crates/starlink-ast/tests/fixtures/plot3d/` and named in `DIST_MANIFEST`, so every stage's tests run from the published archive.

### C changes since the first draft

Six upstream commits touch what this design ports; the port follows each, and the stage that ports it names it:

- `6d89ba24` and `15e7cb3c` (`plot3d.c`, stage 3): `Grid` draws each inner Plot with `ForceExterior` imposed unless the user set `ForceExterior` on the Plot3D or asked for interior labelling, restoring the Plot's state afterwards, and hands a plane's tick positions to its neighbors only when they lie on the shared edge.
- `1e43362d` (`plot3d.c`, stage 3): the refused methods name themselves in their error message.
- `de6e47a3` (`plot3d.c`, stage 1): the loader validates the axis labelling read from a dump (`testloaderhardening` cases 45 to 51).
- `a2cd817d` and `1e829fb5` (`grf3d_log.c`, stages 2 and 4): a justification string shorter than two characters is padded with `C`, an SVG with no camera draws nothing, and `astGrf3DLogFitWindow` refits the page window after a camera set by hand.

### A CmpFrame as a Mapping

In C every Frame is a Mapping.
A plain Frame transforms as a UnitMap (`frame.c`, `Transform`); a Region masks points outside itself; a CmpFrame transforms through a parallel CmpMap of its two components, wrapped in PermMaps when its axes are permuted (`cmpframe.c`, `Transform`), so a CmpFrame holding a Region masks through that component.
`astIsUnitFrame` says whether a Frame is equivalent to a UnitMap, and a CmpFrame is one only if both components are.

FrameSet's `GetMapping` uses this.
`Span` includes, at every node on a path, the node's Frame as a Mapping when it is not a unit Frame, before the edge to the next node and at the node the path ends on.
`astPlot` stores that Mapping in the Plot's FrameSet, so a Plot whose current Frame is a CmpFrame holding a Region has that CmpFrame in a Mapping slot of its dump.
Plot3D over a Region produces exactly this: `SplitFrameSet` builds each side plane's current Frame as a CmpFrame of a picked axis of the base Frame and a picked axis of the Region, and the `region_plot` oracle dump holds `Begin CmpFrame` as `MapB` of the side planes' `Map3`.
The same dump holds Boxes as Mappings inside CmpMaps (from `Frame`'s `MapSplit`, which picks axes from a Frame used as a Mapping) and a `CmpMap` of a `UnitMap` and a 1D `Box` in parallel (from `SplitFrameSet`).

The port today: a Region is a Frame and a Mapping, and a FrameSet is both, but no other Frame is.
`FrameSet::frame_as_mapping` returns a Region as itself, nothing for a unit Frame, and `AST__INTER` for a CmpFrame holding a Region, which `PLAN.md` records as a port gap.
The Native reader refuses a CmpFrame in a Mapping slot (`FRAME_IN_MAP_SLOT_DECLINED`, `serialisation/frame_in_map_slot.ast`), the transform oracle lists `region_in_cmpframe.ast` as untransformable, and both rest on the decision of 2026-10-13 in `docs/issues/frame-in-a-mapping-slot.md`, taken when nobody could name a real use for a Frame in a Mapping slot.
Plot3D over a Region, written by the C library into the oracle, is that use.

## Approaches considered

### Rendering a 3D grid

1. **A camera inside each visual backend**, as in C's PGPLOT and PLplot backends: an `SvgGrf3d` and an `EguiGrf3d` each projecting as they draw.
   Rejected: two 3D implementations to keep in step, egui cannot skew text so each would draw it differently, and rotating the egui view would mean redrawing the whole grid each frame.
2. **One projector over the existing 2D backends, drawing as Plot3D draws.**
   One 3D implementation, `SvgGrf` and `EguiGrf` reused unchanged.
   But measurement would have to go through the camera, which makes Plot3D's layout depend on the viewpoint, against the anti-goal.
3. **Record once, project many times.** *(Chosen by the user, 2026-11-22.)*
   Plot3D draws into a recording `Grf3d` that keeps a 3D scene, measuring text in its own plane with no camera, as VTK does.
   A projector then renders that scene through a camera onto any 2D `Grf`.
   One 3D implementation serves SVG, the web page and egui; egui and the page rotate by re-projecting the scene, not redrawing the grid; and WebGL or CARTA can later consume the same scene.
   Cost, shared with the PLplot backend: text on a face seen obliquely is not foreshortened in the projected views, and the projected text's drawn width follows the 2D backend's font rather than the in-plane measurement.

### How a 3D Plot exposes its drawing methods

1. **Associated types on `Draw`**: the backend (`dyn Grf` or `dyn Grf3d`) and the up vector (`[f32; 2]` or `[f32; 3]`) become associated types, and `Plot3D` implements the one trait, with the methods C refuses returning C's error.
   Closest to C's single vtab; a breaking change to the trait, and six methods that exist only to fail.
2. **A sibling trait `Draw3d`.** *(Chosen by the user, 2026-11-29.)*
   `Plot3D` implements `Draw3d`, with the four methods it draws, over `&mut dyn Grf3d`; `Draw` is unchanged.
   The refused methods do not exist on `Plot3D`, which is how Rust refuses.
   C's only generic driver through these seams is `astRegionOutline` reaching `astBorder`, which `Plot3D` gets its own entry point for, so no dispatch is lost.
   The Plot code has not been released, so no published API changes; the user asked for the Rust-native shape where it is the more obvious one.

### A CmpFrame as a Mapping

1. **`impl Mapping for CmpFrame`.** *(Chosen by the user, 2026-11-29.)*
   The third Frame that is also a Mapping, after `FrameSet` and the Regions, with C's `Transform`, `Simplify`, `MapSplit` and `RemoveRegions`, and the Native reader accepting a CmpFrame where a Mapping belongs.
   C's model, with `FrameSet`'s implementation as the template.
2. **A private wrapper** that `frame_as_mapping` returns and the reader produces, keeping `CmpFrame`'s public surface as it is.
   The same C behavior behind one more type that every Mapping walker must see through.

### The browser page

1. **The same page, a fixed camera**: the first draft's choice; nothing to turn, so weak for checking by eye.
2. **The same page, turned by re-projecting.** *(Chosen by the user, 2026-11-29.)*
   A 3D header builds a Plot3D, the scene is recorded once in WebAssembly, and a mouse drag re-projects it through the Rust camera and projector onto SVG each frame.
   The C SVGs are 26 to 47 KB, so per-frame replacement is cheap; no WebGL and no new dependency; the same projector the C comparison checks; the same path the egui demo takes.
   The FITS and Native outputs of a 3D header are unchanged, so one page is natural.
3. **A new WebGL page** consuming the exported scene: a true 3D view and the shape CARTA will use, but a second renderer that text makes hard, unchecked against C, and Three.js or a lot of hand-written WebGL.
   Later, as its own design.

## Design

### `Grf3d`

A trait in `starlink_ast::grf`, beside `Grf`, with one method per `grf3d.h` function, following the decisions the Plot design made for `Grf` ("A Rust-native trait, wrapped for C later", "Single precision", "The trait follows C's granularity"):

- `line(&mut self, x: &[f32], y: &[f32], z: &[f32])`;
- `mark(&mut self, x, y, z, marker: i32, norm: [f32; 3])`;
- `text(&mut self, text: &str, reference: [f32; 3], just: Justification, up: [f32; 3], norm: [f32; 3])`;
- `text_extent(…same arguments…) -> AstResult<TextBox3d>`, the four corners anticlockwise from the bottom left and the left end of the baseline;
- `char_height(&mut self) -> AstResult<f32>`, one value since the axes are equally scaled;
- `attr`, `cap` (a real method) and `flush` as `Grf` has them, with the existing justification, attribute, primitive and capability enums reused and `AstResult` returns.

`f32` for every coordinate, vector and box; attribute values `f64`; slices for coordinate arrays.

### `LogGrf3d`

A port of `grf3d_log.c`'s logging half, in `starlink_ast::grf` beside `LogGrf`: the same line per call with the same formats (`G3DLine n=%d` and every point at `%.3f`, `G3DMark` with its type and normal, `G3DText`, `G3DTxExt` with the four corners and `bl`, `G3DAttr`, `G3DFlush`, `G3DQch ch=%.6f`), the same attribute defaults and the same error texts, with the scale in millimeters per world unit as a setting (default 200).
`cap` answers false for every capability, as the C does.

Text is measured as `astG3DTxExt` measures it: `TextAxes` from the up and normal vectors with no camera and no flips, then `grf_log.c`'s box arithmetic along the baseline and up directions, in the same `float`/`double` mix and operation order, converted to world units by the scale.
`LogGrf3d` and `SceneGrf3d` share this as one function.
A zero normal and an up vector parallel to the normal do what `grf3d_log.c` does (`AST__GRFER` for each).
The typed `Justification` cannot carry a short, empty or missing justification, so that part of C's behavior does not arise; `VJust::Bottom` (C's `M`) is logged `M` and measured as `C`, as C does.

Checked against `testgrf3dlog.c`'s expectations, ported as the stage 2 tests, and against the 28 reference logs through Plot3D in stage 3 (27 compared, `refused` the named exclusion).

### A CmpFrame as a Mapping (stage 0)

`CmpFrame` implements `Mapping`, as `FrameSet` and the Regions do:

- `nin` and `nout` are its axis count; it has no direction of its own, as a Region has none, and `Invert` is kept as the Regions keep it; its inverse applies each component's inverse, which differs from the forward transformation only for a FrameSet component.
- `transform_into` is C's `cmpframe.c` `Transform`: a parallel `CmpMap` of the two components as Mappings, wrapped in a `PermMap` and its inverse when the CmpFrame's own axis permutation is not the identity, with C's construction order.
  A component as a Mapping is: a Region, itself; a CmpFrame, itself; a FrameSet (a Plot included), itself, which transforms as its Mapping from its base to its current Frame as C's `FrameSet` `Transform` does; any other Frame, `UnitMap::new(naxes)`, which is what C's `Frame` `Transform` builds.
- `rate` is C's generic numerical `Rate` (`mapping.c`), the port's `numeric_rate`: neither `frame.c` nor `cmpframe.c` installs one.
- `simplified` is C's `CmpFrame` `Simplify` (`cmpframe.c:9210`), which the existing `simplify_frame` already ports: the components simplified, the CmpFrame rebuilt when either changed.
- `map_split` is C's `Frame` `MapSplit` (`frame.c:7153`): the picked axes, as a Frame, returned as the Mapping when that Frame is one in the port (a Region, a CmpFrame or a FrameSet), and a `UnitMap` of the picked axes otherwise.
  C returns the picked Frame whatever its class, so a CmpFrame of a SkyFrame and a 1-D Region split on the sky axes gives C a SkyFrame as a Mapping and the port a UnitMap: the same transformation, a different structure, so a Plot3D over such a FrameSet neither writes nor reads C's dump.
  No oracle case has that shape (`region_plot`'s CmpFrames hold two Boxes, and every Mapping slot in the 27 dumps holds a Mapping, a Box or such a CmpFrame), and Plots are not generally passed between programs, so the user accepted the substitution (2026-11-29); it is recorded as a `PLAN.md` port gap naming the exposing input, and the stage 0 probe's split of that subset is a named exclusion.
- `mapping_without_regions` is C's `CmpFrame` `RemoveRegions` (`cmpframe.c:7786`).
- `equal` as a Mapping is the Frame comparison that `CmpFrame` already has.
- No `map_merge`: C's Frames have none.

`FrameSet::frame_as_mapping` returns a non-unit CmpFrame as itself and the `AST__INTER` path goes; `FrameSet::mapping` then has C's structure for every path.
The Native reader accepts a `CmpFrame` node where a Mapping belongs, as it accepts a Region there, so `frame_in_map_slot.ast` (a FrameSet with a CmpFrame of two plain Frames in `Map3`) reads, and so does every Plot3D dump.
A plain Frame in a Mapping slot stays refused, by the same decision as before, narrowed to the classes that are not Mappings in the port.

What this closes, each with its companion test: `FRAME_IN_MAP_SLOT_DECLINED` (`test_frame_in_map_slot.rs`), the `DEFERRED_LOAD`, round-trip and read-warnings entries for that fixture (`PLAN.md` section 6), and the forward entry for `region_in_cmpframe.ast` in `UNTRANSFORMABLE`, whose transform is then compared with C's oracle sections like any other.
The refusal of a plain Frame is re-pinned by a new fixture from the same probe (`tools/oracle_fixtures/frame_in_map_slot_probe.c`), a FrameSet C writes with a plain Frame in a Mapping slot, and `test_frame_in_map_slot.rs` reads that one instead.

Its oracle is a C probe extending that one: FrameSets whose current Frame is a CmpFrame of a Frame and a Box, of two Boxes, and of a Box and a Frame with the CmpFrame's axes permuted; for each, the dump of `astGetMapping(base, current)`, `astTranN` forward and inverse through it on points inside and outside the Box, the dump after `astSimplify`, `astMapSplit` on each axis subset, and the dump after `astRemoveRegions`.
The port matches each byte for byte or value for value.

The documentation of the difference from C goes in three places in the same stage: `docs/issues/frame-in-a-mapping-slot.md` gets a revised decision dated 2026-11-29 naming Plot3D over a Region as the use case, and keeps the plain-Frame refusal; the port design spec gets a revision to "Sibling traits, no hierarchy" saying three Frames are also Mappings (`FrameSet`, `Region`, `CmpFrame`) and a plain Frame is not, where C's are all Mappings; and `CmpFrame`'s module documentation states the same for crate users.
`CHANGELOG.md` records the addition.

### `Plot3D`

Built as C builds it: a `Plot` part over the 3D FrameSet, holding Plot3D's own attributes (`Norm`, `RootCorner`) and C's bookkeeping, plus three inner `Plot`s, one per face.
C builds the Plot part as a dummy 2D Plot and then swaps in the 3D Frames (`astInitPlot3D_`); the Rust construction follows the same steps, and `SplitFrameSet`, `Fset3D`, `CreatePlots`, `SetPlotAttr`, `StoreAxisInfo`, `ChangeRootCorner` and `UpdatePlots` are ported at C's granularity.

Each inner Plot draws through a private adapter that implements `Grf` on top of the caller's `&mut dyn Grf3d` and a face, porting C's `Plot3DLine`, `Plot3DText` and the rest one for one.
This replaces C's registration of graphics functions and its Grf context KeyMap; nothing about it is public.

`Plot3D` implements `Frame` and `Mapping` as `Plot` does, but has no `frameset_mut()` escape hatch: C's `Plot3D` overrides `SetCurrent`, `ClearCurrent` and `RemoveFrame` to keep its inner Plots in step, and a raw FrameSet handle would bypass that.
Its `transform` is the FrameSet's, not Plot's normalizing and clipping one, as in C.
`Plot3D` has each Plot attribute accessor by Plot's name, but its setters and clearers return `AstResult<()>` even where Plot's return `()`, because each brings the inner Plots up to date, as C's `VSet` and `Clear` run `UpdatePlots` and report its errors through the status.

Native save and load are byte for byte with C, including the nested `PlotXY`, `PlotXZ` and `PlotYZ`, and the loader validates the axis labelling as `de6e47a3` does.
The attribute-string layer gains Plot3D: `Norm`, `RootCorner`, axis 3 on per-axis Plot attributes, and the plane suffixes.

Two C defects are baked into the oracle, and the user chose to fix them upstream rather than mirror them (2026-11-29): the four attribute functions send `_XZ` to the YZ Plot and `_YZ` to the XZ Plot (`plot3d.c:2396`, seen in `planes.log`), and `Dump` writes `Norm` with its set flag always zero, so a set `Norm` is never read back (`plot3d.c:7636`; `norm.dump` has no `Norm` card, and `Equal` does not compare `Norm`, so the round trip could not notice).
The C plan is `reference/starlink-ast/docs/superpowers/plans/2026-11-29-plot3d-oracle-fixes.md`; it also brings the C logging backends' SVG the improvements the Rust `SvgGrf` has: escaped text, an opt-in erase polygon written as `SvgGrf` writes it, and 2D text turned the right way in whole degrees (`grf_log.c` turns it the wrong way in 5-degree steps, which `SvgGrf`'s default mirrors).
Starlink/ast PR 118 implements that plan, and goes one step further: blanking under text is on by default in both logging backends (`astGrfLogSetSvgErase( 0 )` turns it off), so every 2D and 3D reference SVG gained a polygon before each text and the extra case is `svg_noerase`.
When the pin moves, `SvgGrf`'s defaults follow the fixed C: text turned the right way in whole degrees, escaped, and drawn over a cleared box, so `SvgOptions::erase_under_text` defaults to on; the twenty 2D reference SVGs and the five 3D ones are re-mirrored; `equal_aspect`'s tenth-of-a-degree angle stays a Rust addition.
Stage 1 lands after the pin moves to a C with those fixes and the regenerated `planes`, `norm` and `svg_behind` references are mirrored; stage 0 does not wait.

Drawing follows the C at the pin, including `6d89ba24` and `15e7cb3c`: `draw_grid` imposes `ForceExterior` on each inner Plot unless the Plot3D's own `ForceExterior` is set or its `Labelling` is interior, restores the Plot's state afterwards, and hands tick positions between planes only from exterior labels.

### `Draw3d`

A trait in `starlink_ast::plot3d`, beside `Plot3D`, the 3D counterpart of `plot::Draw`:

- `draw_grid(&mut self, grf: &mut dyn Grf3d)`;
- `draw_border(&mut self, grf) -> AstResult<bool>`;
- `draw_text(&mut self, grf, text: &str, position: &[f64], up: [f32; 3], just: Justification)`;
- `draw_mark(&mut self, grf, positions: &PointSet, marker: i32)`.

`Plot` gains a crate-private `set_tick_values(axis, major, minor)`, ported from `plot.c`'s `SetTickValues` with C's meaning of an empty list, which `Plot3D::draw_grid` calls on its inner Plots as `plot3d.c`'s `Grid` does.
It is not public API: C's `astSetTickValues` is protected, Plot3D is its only caller, and `plot3d.c`'s own `SetTickValues` is one of the refusals.
`Plot3D` has its own `draw_region_outline`, because C's `astRegionOutline` reaches `astBorder` through the vtab and the inherent `Plot::draw_region_outline` calls Plot's.
The methods C refuses on a Plot3D (`BoundingBox`, `Clip`, `Curve`, `GenCurve`, `GridLine`, `PolyCurve`, `SetTickValues`) do not exist on `Plot3D`; the `refused` oracle case, whose log is C's error lines, is a named exclusion in the stage 3 comparison with that reason, and the attribute-string layer, which has no drawing methods, is unaffected.

### Recorded scene, camera and projector

`SceneGrf3d` implements `Grf3d` by recording: polylines, markers and text, each text item with its string, reference point, justification, up and normal vectors and the attributes in force (color, width, style, size, font).
It answers `text_extent` and `char_height` with the measurement `LogGrf3d` uses, so the projected pictures show the layout that was checked against C.
The recorded scene is public, so a renderer outside the crate (WebGL, CARTA) can walk it.
Because `starlink-ast` is published, its types are `#[non_exhaustive]` and read through accessors, so fields can be added without a breaking change.

`Camera`: eye, target, up vector and screen distance, perspective or orthographic (screen distance zero), ported from `grf3d_log.c`'s camera: `SetCamera` (the u, v, w axes built from the eye, target and up vector), `transform` (a tangent-plane or orthographic projection, with a point in the eye's plane flagged as unprojectable), `FitWindow` (the window the projected box fills with a 5 per cent margin) and `AutoCamera`.
The camera mathematics is unit-tested against `testgrf3dlog.c`'s camera expectations.

The projector renders a scene through a camera onto any `&mut dyn Grf`: polylines and markers by projecting their points, text as `grf3d_log.c`'s `SvgText` draws it, at the projected reference point, rotated to the projected baseline, at the projected character height, with `FlipTextAxes`' flips applied at draw time so text seen from behind or upside down reads normally while keeping its box.

**Checked against C's SVG, without being shaped by it.**
The projector is free to work as suits Rust: walk the scene in any order, sort by depth, batch, vectorize, keep its own float operation order.
It is not required to match `grf3d_log.c`'s SVG byte for byte, because C draws call by call as it goes and matching that would fix the projector's structure to an implementation detail of the C.
Instead a comparator parses the five reference SVGs and the projector's SVG for the same Plot3D and camera, and matches them element for element, ignoring order: each polyline's points, each marker, and each text's string, anchor, baseline, angle and font size.
Positions may differ by one pixel, the rounding to integer pixels both sides do; angles and font sizes by one unit.
That tolerance is the comparator's documented rule from the start, stated in its source with this reason; a case needing more goes in a named exclusion list with its reason and a companion test that fails when it starts passing (CLAUDE.md, "Comparators and skip modes").

`grf3d_log.c` rotates text by the projected baseline's angle in whole degrees, where `grf_log.c` turns it the wrong way in 5-degree steps and `SvgGrf`'s default mirrors that.
The C plan below fixes `grf_log.c`, and stage 4 comes after the pin moves to the fixed C, so `SvgGrf`'s default then writes whole degrees the right way and the stage 4 comparison draws with the default options.

All of these live in `starlink-ast`, which needs no new dependency for them.

### SVG, egui and the browser page

- SVG: a Plot3D drawn into a `SceneGrf3d`, projected at a fixed camera onto `SvgGrf`.
- egui demo (`crates/ast-plot-demo`): a 3D mode that records the scene once, re-projects it onto `EguiGrf` each frame, and turns the camera with the mouse; re-recorded only when an attribute or the case changes.
  The camera starts at the auto camera and a drag orbits it about the box's center, a wheel zooms the window; the egui demo and the page share this model.
- Browser plotter (`crates/ast-plotter-wasm`, `web/plotter/`):
  - When the FrameSet read from the header, after the version character is applied, has a selected (current) Frame of three axes, the binding builds a Plot3D instead of a Plot.
    The plot box comes from `NAXIS1` to `NAXIS3` as the 2D box comes from the first two (100 when absent), the graphics box is the unit cube, and the scene is recorded at `grf::legible_scale` of the auto camera's window (see the screen-aligned text bullet below for why).
  - The binding records the scene once and returns the SVG at the auto camera along with that camera's parameters; a second export re-projects the last recorded scene through a camera the page gives and returns the SVG.
    The scene lives in the drawing Worker between messages; the page sends one projection request at a time while a drag is in progress and keeps only the latest, and replaces the SVG as it does today.
    A redraw stops the Worker and starts again, as today, so a stale scene cannot outlive its header.
  - The grid panel gains the camera controls when the grid is 3D: drag to orbit, wheel to zoom, a perspective-or-orthographic switch and a reset to the auto camera.
    The FITS-WCS and Native panels are unchanged.
  - The example menu gains a spectral cube (`skyspec3d.head`, the oracle's `cube` input).
  - The 3D path draws with the same `page_look` settings as the 2D path (text over a cleared box, equal aspect, Unicode minus signs).
  - The page and the egui demo draw text screen-aligned (`ProjectOptions::screen_aligned_text`): each string at the size it would have facing the camera at its depth (its character height measured along the camera's up axis from its reference point), turned to its projected baseline and flipped as C flips it, over a box the backend clears, where the SVG compared with the oracle keeps C's text in the plane of its face; the demo's "Flat text" switch turns its mode off.
    The size is the one the inner Plots laid the text out for, so text neither collapses edge on nor overflows its gaps, and it scales with the grid as the view zooms.
    Both record the scene at `grf::legible_scale` of the auto camera's window, at which a character is a fiftieth of the window high, the projector's nominal character (text size 1, 4 mm on its 200 mm page), so the 2-D backend draws text facing the camera at the target's depth at its own nominal font, as it draws a 2-D plot's text, rather than at the oracle's 200 mm per world unit; the demo's rows that give an `mm` scale keep it.
  - Checked natively: for the cube example, the binding's SVG at the auto camera equals the projector's SVG of the same Plot3D at the same camera and `SvgGrf` settings, and its FITS-WCS and Native outputs equal the C probe's, which `fits_plotter_probe.c` gains the cube for (its grid output is C's error, since `fplottest.f` draws a 2D Plot; the page's 3D grid is the port's addition).
    The turning itself is checked by eye.

### The WebGL follow-on

Not designed here.
What this work leaves it: the public scene types and their accessors, a camera with C's parameters, and the knowledge that text in the scene is a string with a reference point, two in-plane axes and a character height, so a WebGL renderer draws it as a billboard, a texture atlas or an HTML overlay of its choosing.
A binding export of the scene (JSON or typed arrays) is that design's first task, not this one's.

## Stages

One ticket, one stacked PR per stage.
Every stage is gated on the mirrored oracle; none waits on anything outside this repository.

0. **A CmpFrame as a Mapping.** `impl Mapping for CmpFrame`, `FrameSet::mapping` with C's structure, the Native reader accepting a CmpFrame in a Mapping slot, the four exclusions closed and the plain-Frame refusal re-pinned, the probe, and the three documentation changes.
   Its own PR, since it changes existing classes.
1. **`Plot3D` as an object** (after the pin moves to the fixed C; done 2026-11-29). Construction, every attribute with C's defaults, the attribute-string layer, `Transform` and the FrameSet overrides, Native save and load byte for byte (the 27 oracle dumps, `testplot3d.c`'s checkdump test, and construction and attribute probes), the loader validation of `de6e47a3`, and the seven `HARDENING_EXCLUDED` cases, the `testcast.c` and `testcorruptinput.c` Plot3D cases, and the expected-unread list closed.
2. **`Grf3d` and `LogGrf3d`** (done 2026-11-30). `testgrf3dlog.c`'s expectations ported as tests, except the three that need the camera and SVG (stage 4) and the short-justification case, which the typed `Justification` cannot express.
3. **Drawing** (done 2026-11-30). `Draw3d` on `Plot3D`, the crate-private `set_tick_values` on `Plot`, the private per-face `Grf` adapter, the two `ForceExterior` commits, and the 28 reference logs, 27 of them byte for byte (the `refused` case a named exclusion, and the `planes` log's 32 leading construction lines a named divergence); `testplot3d.c`'s grid test through `LogGrf3d`.
4. **Scene, camera, projector and SVG** (done 2026-11-30). The five reference SVGs through the order-free comparator, polygons included; the camera against `testgrf3dlog.c`.
5. **egui 3D mode** (done 2026-11-30; the by-eye check is the user's). Checked by eye.
6. **Browser plotter 3D mode** (done 2026-11-30; the by-eye check and the smoke test are the user's). The cube example checked natively as above; the turning by eye.

A later ticket: the WebGL page.

## Decided by the user

- Plot3D is ported for CARTA (issue #12) and must be checkable by eye without CARTA: SVG, egui and the page all render it (2026-11-22).
- Record once, project many times (2026-11-22).
- Text is measured as `grf_log.c` measures it, in the text's own plane, by both the C 3D log and the Rust scene recorder (2026-11-22).
- The Rust projector is compared with `grf3d_log.c`'s SVG element for element, but its performance and structure are not compromised to match the C's implementation details (2026-11-22).
- The scope is everything `plot3d.c` does, checked against the mirrored oracle; not the C ABI and not issue #12's API (2026-11-28).
- The page turns the grid by re-projecting through the Rust projector now; a WebGL page comes later (2026-11-28).
- A sibling `Draw3d` trait rather than associated types on `Draw`; the Rust-native shape is preferred where it is the more obvious one, and the Plot code has not been released (2026-11-29).
- `impl Mapping for CmpFrame`, with the difference from C documented (2026-11-29).
- A plain Frame picked out of a CmpFrame used as a Mapping becomes a UnitMap: C's transformation, not C's dump, acceptable because Plots are not generally passed between programs (2026-11-29).
- The two Plot3D defects in the oracle are fixed upstream first, together with the SVG improvements, rather than mirrored (2026-11-29).
- The interactive views, the browser page and the egui demo, draw text screen-aligned, at the recorded text size at the backend's nominal scale, a deliberate departure from C's in-plane text, because in a turned view a title on a face seen edge on shrinks to a pixel and vanishes; the comparison with the oracle keeps C's model (2026-11-30).

## Calls made by Claude, not yet reviewed by the user

- Stroke-font projected text is out of scope, addable later as a projector option.
- The scene, camera and projector live in `starlink-ast`, not `ast-plugins`.
- `Plot3D` holds its inner Plots by composition, and the per-face `Grf` adapter is private.
- The stage order and split above, with the CmpFrame work as its own stage 0.
- The scene types are `#[non_exhaustive]` with accessors.
- No `frameset_mut()` on `Plot3D`.
- `Draw3d` lives in `starlink_ast::plot3d` and `Grf3d` in `starlink_ast::grf`.
- The `refused` oracle case is a named exclusion rather than a test of runtime errors.
- `set_tick_values` is crate-private on `Plot`, as C's `astSetTickValues` is protected; the first draft had it on the public traits.
- The page's 3D path uses `page_look`, and its native check compares with the projector at the same settings; no new `SvgOptions` field, since the fixed C makes `SvgGrf`'s default rotation match `grf3d_log.c`'s.
- A plain Frame in a Mapping slot stays refused, and the refusal is re-pinned by a new C-written fixture.
- The documentation of the C difference goes in the decision record, the port design spec and `CmpFrame`'s module documentation.
- The page detects 3D from the selected (current) Frame's axis count after the version character is applied, uses the unit cube and records at `grf::legible_scale` of the auto window, starts at the auto camera, keeps the scene in the Worker, and takes one cube example.
- The egui demo and the page share the orbit camera model (drag orbits, wheel zooms the window).
- The SVG comparator's tolerance is one pixel in position and one unit in angle and font size.
- The typed `Justification` of `Grf3d` cannot carry a short, empty or missing justification, so `LogGrf3d` has no counterpart of C's padding with `C`; if wrong, C's `test_short_just` is not ported and a C-ABI shim passing raw strings would need its own padding.
- `Plot3D`'s Plot attribute setters and clearers are fallible, returning the errors of bringing the inner Plots up to date rather than swallowing them; and the invisible grids that bring them up to date draw through each face's adapter over a crate-private measuring backend standing in for the 3-D graphics C always has linked, `MeasuringGrf3d`, which answers style attributes and measures text as `grf3d_log.c` does, so that setting a grid line style succeeds as it does in C linked with any working 3-D backend, and the Plot3D oracles link `grf3d_log` (the `grf3dlog-ownerr` probe recipe) rather than the stub `grf3d`, which refuses the call.
- A Plot3D read from a dump recovers its graphics box from the corners of its XY and XZ Plots, correcting for the mirroring its root corner has applied, where C's loader leaves the box uninitialized because the dump does not hold it (`docs/issues/c-library-quirks.md`, "A Plot3D read from a dump has no graphics box", proposes the upstream fix).
- The loader refuses a dump whose `PixFrm` names no Frame with `AST__LDERR` and the message of a range check proposed upstream, where C reads the index unchecked (`c-library-quirks.md`, "Plot3D's loader takes `PixFrm` unchecked").
- The Plot part of a Plot3D's dump reads its per-axis Plot attribute values through a crate-private `DumpedAxisValues` trait that `Plot` and `Plot3D` each implement with their own getters, so an unset value in a comment card is the labelling inner Plot's, as C's Plot `Dump` reads it through the vtab; a seam rather than editing the node afterwards, because a bad value can decide whether a card is written.
- A string of attribute settings, or of names to clear, brings the inner Plots up to date once, after the whole string, as C's `VSet` and `Clear` do: a transient `defer_update` flag on the `Plot3D` holds back the per-attribute updates of its typed setters while the string runs and is reset afterwards, error or not.
- A get of an unset attribute whose default C computes by drawing a grid (`Gap`, `Grid`, `Labelling`, `Edge` and the rest) is answered by an invisible grid measured through `MeasuringGrf3d` at its fixed scale of 200 mm per world unit, the default scale of `grf3d_log.c` that the probe's C was linked with: on the Plot3D, a grid of a copy of the Plot3D, after which the Plot part's recorded values are read, as C's `GetUsed*` reads them after its `astGrid` (the Plot3D's grid records none of them, so they read as unset: `-1`, `<bad>`); through a plane suffix, a grid of that inner Plot on its face.
  The C library measures through whatever 3-D graphics it was linked with, at that backend's scale; the port has no linked backend, so a program that draws through a `Grf3d` at another scale may read a drawn default that its drawing does not use. If that is wrong, the cost is a way to give the Plot3D the backend, or the scale, its attribute strings measure with.
- A Frame attribute set through a Plot3D keeps C's order of `RemapFrame`, which brings the inner Plots up to date before the current Frame is remapped, by a transient `deferred_remaps` field on `FrameSet`: while `Plot3D::with_plot_integrity` has it set, `FrameSet::remap_frame` queues each remapping instead of carrying it out, and the Plot3D then makes the Frame current through its own `set_current` before carrying out each one, as C's virtual `astSetCurrent` calls do.
  It is a change to a core public type for one subclass, invisible from outside the crate and reset by `Clone`; if it is wrong, the alternative is a FrameSet remapping hook that a class built on a FrameSet overrides, which would touch every caller of `remap_frame`.
- Two `#[doc(hidden)]` methods with defaults on the public `Frame` trait, `select_current_frame` and `select_base_frame` in `frames/mod.rs`, are the seam through which finding a Frame or a conversion selects a FrameSet's current or base Frame, so that a Plot3D brings its inner Plots up to date there as C's `FindFrame` and `ConvertX` reach plot3d.c's `SetCurrent` through the vtab; `Plot3D::as_frameset_mut` returns `None` so that no caller changes its FrameSet past them.
  If it is wrong, the cost is two hidden trait methods to remove and the Plot3D's `find_frame` and `convert` updates to route some other way.
- Plot3D does not mirror C's LogTicks and LogLabel left set on an inner Plot after a grid that fails, inheriting the 2-D Plot's decision (`docs/issues/c-library-quirks.md`, "A grid that fails leaves LogTicks and LogLabel set on the Plot"), where the port's grid puts them back; this is an exception to the plan's constraint of Native output byte for byte with C, quirks included, and `STRING_DUMP_EXCLUDED`'s one case, `update_fails`, records it.
  If it is wrong, the cost is one dump after a failed update that differs from C's in those cards, and mirroring the leak would mean changing the 2-D Plot's grid error path too.
- The typed `RootCorner::from_str` error quotes the value it was given, where C quotes `""` (`c-library-quirks.md`, "Plot3D reports an unusable RootCorner from one character before the setting"); the attribute strings print `""`, as C does.
  If it is wrong, the typed message is one string to change.
- Four `Frame` methods that return nothing, `set_active_unit`, `store_use_defs`, `set_frame_flags` and `apply_axis_overlay` in `plot3d/forward.rs`, still bring the inner Plots up to date after their change, as C does, but drop the error of doing so, since their trait signatures return `()`; the `plot3d` module documentation says so.
  If it is wrong, the cost is a stale inner Plot after a failed update through one of those four methods with no error visible, and the fix is fallible signatures on four trait methods.
- The `Grf3d` methods carry no `#[doc(alias)]`, as `Grf`'s do not, because the C-docs gate requires a ledger row for every alias and the graphics interface has no rows (its C functions carry no documentation headers).
- A single recorded tick counts as increasing in `extend_ticks`, where C reads past the tick.
  If it is wrong, a plane with one tick is extended where C's behavior is undefined, so a grid could differ from C's in that case.
- Tick values handed to a neighboring plane are cleared after the plane's grid fails or not, and the inner Plot's `ForceExterior` is restored on the error path too, where C's status convention skips both (`docs/issues/c-library-quirks.md`).
  If it is wrong, a Plot3D whose grid failed differs from C's in the stored tick values and the `ForceExterior` card of a later dump.
- `draw_grid` reads each inner Plot's `Edge(1)` through `Plot::used_edge_with`, which gives the set value, else the edge an invisible grid of that Plot finds when drawn on its face through the caller's backend, as C's `astGetC( plot, "Edge(1)" )` does through the Plot's registered graphics; the backend therefore logs that grid's measurement calls (`G3DTxExt`, `G3DQch`, and `G3DAttr` when a style is set), as C's does, and the draw probe's `grid_after_clear_edge` case pins the whole log.
  If it is wrong, the cost is an unlogged or extra measurement line in a grid drawn after an inner Plot's edge was cleared through `plane_mut`.
- The Plot part's attribute-only graphics adapter refuses every other graphics call.
  If it is wrong, a path that should draw through it fails with an error where C draws.
- `draw_border` draws nothing after an error, where C draws the three box edges from the corner opposite `LLL`, whatever the root corner (`c-library-quirks.md`; `DRAW_DIVERGENCES` records it).
  If it is wrong, a program that relied on C's edges after an error gets none, which is unlikely since the error is reported.
- `draw_text` and `draw_mark` restore their style on every path, where C leaves it set after an error.
  If it is wrong, a program that relied on the leftover style gets the backend's previous one.
- Construction makes no graphics calls, where C's construction sets and restores styles on its linked backend while finding the inner Plots' default edges, so the `planes` log's 32 leading `G3DAttr` lines are dropped as `CONSTRUCTION_LOG_DIVERGENCES` (counted in `PLAN.md` section 6).
  If it is wrong, a construction-time call that affected the drawing would go unseen, though the set-and-restore pairs cannot.
- `draw_text` refuses a position shorter than the current Frame's axes with `AST__NCPIN`, where C reads past the end.
  If it is wrong, a short position that C tolerates by reading garbage gets an error.
- `Grf::fill_polygon` is added to the 2-D backend trait, additive with a default no-op, and the SVG comparator compares polygons.
  If it is wrong, a third-party `Grf` that wants filled polygons must override a method it did not know about, and a polygon difference from C's SVG would pass unseen if the comparator stopped comparing them.
- The projector requires the 2-D backend's own text blanking to be off, except with screen-aligned text, where it draws no box of its own and the backend's blanking is wanted.
  If it is wrong, a backend that blanks under text itself draws a page-model box that does not match C's projected box, so its text would blank the wrong area.
- `VJust::Bottom` (C's `M`) is handed to the 2-D backend as the alphabetic baseline, as C's 3-D text draws it.
  If it is wrong, projected text with that justification sits a descender's height off where a caller expects the bottom of the box.
- The text `Size` is handed over as `proj_px / nominal_px`, raised so the backend's font size is at least 1, where C computes `(14 * proj) / nominal`.
  If it is wrong, a font size can differ from C's in its last bit at a `.5` boundary, which is within the comparator's one-unit rule.
- `test_svg_no_camera` is not ported, since the port's projector always has a camera.
  If it is wrong, the case where C writes no camera-dependent SVG has no counterpart test.
- `Window` is separate state from `Camera`.
  If it is wrong, a caller that expects one object to carry both must hold two, and the fix is a combining wrapper.
- The projector renders the scene in recorded order, which the design gives for free and which matches C's adjacency.
  If it is wrong, a backend that sorts for depth would need a scene reordering step the projector does not have.
- A polyline left with fewer than two projectable points draws nothing, where C writes an empty element.
  If it is wrong, an SVG differs from C's by an empty element, which the comparator would count; no reference SVG has one.
- The turning of a 3-D view is an `Orbit` in `starlink-ast` (azimuth about +z from +x, elevation above the x-y plane, distance and a perspective flag), shared by the demo and the browser page, with the defaults 0.5 degrees per pixel of drag and elevation clamped to plus or minus 89 degrees.
  If it is wrong, the browser page inherits the model and its feel, and a different convention changes `Orbit` and both front ends.
- The auto camera's window is held fixed while orbiting, since refitting it on every frame would rescale the picture with every drag.
  If it is wrong, the grid's apparent size changes as it turns.
- The wheel zooms by scaling the window (`Window::scaled`) in both perspective and orthographic views, by a factor of 1.1 per 50 points, with the zoom clamped to 0.2 to 10 times the auto window; the orbit's distance stays the auto distance, so the eye never enters the box, and the "Perspective" switch changes only the screen distance (the auto distance, or zero for orthographic), leaving the zoom alone.
  If it is wrong, a user cannot move the eye closer for a stronger perspective, which the design never asked for.
- The 3-D picture keeps the window's aspect ratio: it is drawn in the largest rectangle centered in the panel with the window's width-to-height ratio, and the drag still works over the whole panel.
  If it is wrong, bands of empty panel border the picture, where filling the panel would stretch the box.
- Dragging down raises the eye, which is the sign the plan's test pins and a by-eye convention.
  If it is wrong, one sign in one function flips it.
- The browser binding's orbit parameters on the wire are `(azimuth, elevation, zoom, perspective)`, with `zoom` a window scale factor, not an eye and a target.
  If it is wrong, a page that wants to place the eye exactly needs the wire format widened, and the binding and the page change together.
- The browser binding takes one `plot` request, which records the scene, and later `project` requests that re-project it, the scene being kept in a wasm-side thread-local, which is lost when the Worker is terminated, so a redraw replots.
  If it is wrong, a second recording per turn would be needed, or a scene export the design defers.
- The page's drag turns 0.5 degrees per pixel and the wheel zooms by 1.1 per notch, clamped to 0.2 to 10, with at most one projection in flight and the latest view held back until its reply.
  If it is wrong, the feel is off or a slow projection lags the drag, and the numbers are constants in `plotter.js`.
- Pointer handling is on the grid's container over the `<img>`, not on the image.
  If it is wrong, a drag that starts on the margin or leaves the image is lost, and the listeners move.
- The cube example is the unit cube with its base box from `NAXIS`, not the oracle row's -1 to 1 box.
  If it is wrong, the cube's grid differs from the C row's, and the example's header changes.
- The 3-D path in the binding uses its own `SvgOptions`, with no equal-aspect mapping and the backend's own blanking under its screen-aligned text, and the SVG is letterboxed to the window's aspect.
  If it is wrong, text is blanked or stretched differently from the page's 2-D grids, and the options are one struct.
- The premise that C's 2-D `astPlot` refuses a 3-axis Frame is wrong: it draws the Frame's first two axes (`Fset2D`), so the C probe's `cube.svg` is a real RA and Dec grid, and the port's 3-D SVG is not compared with it (`NOT_COMPARED`, with a companion test that the C SVG is a 2-D grid).
  If it is wrong, the cube's SVG has no C comparison, which the follow-ups in `PLAN.md` close with a unit-cube row upstream.
- The smoke test checks that concurrent projections reply with their own ids; the stale-reply drop and the turning are checked by eye, since the drop lives in `plotter.js`, which Node does not run.
  If it is wrong, a regression in the page's id check reaches the user before a test.
- egui's 12-point base font is used against the SVG's 14 pixels, so the demo's 3-D labels are slightly smaller by eye than the reference SVGs'.
  If it is wrong, labels read small, and the fix is a scale on the font size in the demo's adapter.
- The unit-square adapter scales points into the unit square but passes the text up vector through unscaled, as the stage 4 ruling decided.
  If it is wrong, text on a window that is not square leans differently from where a caller expects.
- The demo's 3-D case list is the oracle's grid-only rows, with their `mm` scale, plus a unit-cube case from the 3-D FITS header, 20 in all.
  If it is wrong, a case the user wants is missing, and adding one is a row.

## Left to the builder

- The comparator's parsing of SVG (no new dependency in `starlink-ast`; a test-only parser of the subset both sides write is enough).
- The names and fields of the scene types, `TextBox3d` and `Camera`.
- How a drag maps onto azimuth and elevation, the wheel's step, and whether the page's camera is sent as eye, target, up and screen or as orbit parameters.
- How the page's 3D request is shaped (one call returning the SVG and the camera, or two), provided the scene is recorded once per header.
- How Plot's 2D assumptions, if any remain outside the per-axis attribute arrays (already sized three), are generalized for the Plot part of a Plot3D.
- The egui demo's 3D cases, including how a Native input such as `plot3d-test1.ast` becomes a case beside the FITS-header ones.
- Which inner-Plot state the `ForceExterior` imposition saves and restores, read from `plot3d.c` at the pin.

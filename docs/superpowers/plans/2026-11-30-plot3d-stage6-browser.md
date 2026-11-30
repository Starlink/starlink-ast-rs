# Plot3D Stage 6: Browser Plotter 3-D Mode Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the browser FITS plotter recognize a 3-D header, build a Plot3D, record its scene once in wasm, and turn the grid by re-projecting the recorded scene through the Rust projector onto SVG as the user drags.

**Architecture:** The binding's `plot` keeps its signature and 2-D outputs; when the selected Frame has three axes it takes a 3-D branch: a Plot3D over the unit cube, its scene recorded at scale 200, the auto camera's SVG returned, and the scene kept in a wasm-side thread-local together with its box. A new `project(azimuth, elevation, zoom, perspective, width, height, page_look)` export re-projects the kept scene onto a fresh `SvgGrf`, with `zoom` the window's scale factor relative to the auto window. The page shows camera controls only for 3-D results, captures pointer drags and the wheel on the grid panel, and sends orbit parameters to the Worker in a separate message kind that is not debounced with redraws. The cube example (the 3-D FITS header) joins the example menu; natively, the binding's auto-camera SVG equals the projector's own output for the same Plot3D, and the FITS and Native outputs match the C probe.

**Tech Stack:** `crates/ast-plotter-wasm` (unpublished; `wasm-bindgen` pinned), `web/plotter/` (plain HTML, JS, CSS, a Worker), `tools/build_plotter.sh`, `tools/plotter_smoke.mjs`; `starlink-ast`'s stage 4 API and stage 5's `Orbit`.

**Spec:** `docs/superpowers/specs/2026-11-22-plot3d-design.md`, "### SVG, egui and the browser page", "## Stages" (stage 6), "## Decided by the user" (option 2: the same page, the scene recorded once in wasm, drag re-projects through the Rust projector onto SVG; WebGL later), "## Left to the builder"; and `docs/superpowers/specs/2026-11-21-wasm-fits-plotter-design.md` (the binding, page, build and checks). The scout's map is `/lscratch/timj/plot3d-stage56-notes.md` while it exists.

## Global Constraints

- Branch `u/timj/plot3d`, on top of stage 5 (needs `Orbit`).
- "The same page; a 3-D header builds a Plot3D, the scene is recorded once in wasm, drag re-projects via the Rust projector onto SVG" (the user's decision of 2026-11-29); WebGL is a later ticket.
- The `plot(...)` export's signature and its 2-D outputs (SVG, FITS-WCS, Native) do not change; `PLOTTER_EXCLUDED` stays as it is; the 17 existing native cases keep matching.
- The 3-D branch chooses its own `SvgOptions` (`width`, `height`, `erase_under_text: false`, `equal_aspect: false`, `unicode: page_look`) and `ProjectOptions { page_width: width, page_height: height, erase: true }`; the page's `page_look` square mapping and PGPLOT text sizing are 2-D only.
- The wasm32 build and the smoke test run through `tools/build_plotter.sh [--smoke]`, which needs the wasm32 target and the pinned `wasm-bindgen-cli`; if this host lacks them, the native tests and the CI job `plotter-wasm` are the gate and the hand-over says so.
- `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings`; strip only the three conda variables for cargo, never `env -i`; the pinned `wasm-bindgen = "=0.2.130"` stays.

## Review Focus

1. A 2-D header after a 3-D one: the kept scene must not leak into the next result; `plot` clears the thread-local on a 2-D result and `project` reports "no 3-D scene" then. Task 2's `project_after_a_2d_plot_is_an_error`.
2. A stale projection reply arriving after a new `plot`: the page drops replies whose `id` is not the latest of their kind. Task 3's `plotter.js` id check.
   The smoke test drives `worker.js`, which has no stale-reply logic, so it checks that concurrent projections reply with their own ids; the drop itself is checked by eye: drag fast, then stop, and the picture settles on the last view.
3. A header with `NAXIS = 3` but a two-axis WCS (a degenerate third axis): the current Frame decides, not `NAXIS`; the 2-D path runs. Task 1's `naxis_3_with_a_2d_frame_stays_2d`.
4. Dragging to the pole or zooming without limit: `Orbit`'s elevation clamp and the zoom's clamp to 0.2 to 10 hold in the binding too. Task 2's `project_clamps_the_orbit`.
5. The cube at the auto camera must look like the oracle's drawing of the same header: the binding's SVG equals `project_scene`'s output byte for byte for the same Plot3D, settings and camera. Task 1's `cube_svg_equals_the_projectors`.
6. A window whose aspect ratio differs from the requested `width × height`: the SVG is the largest box of the window's aspect ratio within it, so the box is not stretched. Task 1's `the_svg_keeps_the_windows_aspect`.

## Decisions

- **Detection** (`src/lib.rs`, after `select_version`): the selected Frame's `naxes() == 3` takes the 3-D branch; otherwise the 2-D path runs unchanged.
- **The 3-D branch**: pbox from `naxis(fc, "NAXIS1..3")` (100 when absent) as `[0.5, 0.5, 0.5, n1 + 0.5, n2 + 0.5, n3 + 0.5]`; gbox `[0, 0, 0, 1, 1, 1]`; `Plot3D::new(&frame, gbox, bbox)`, `set_attributes(plot_settings)`; `SceneGrf3d::new()` (scale 200), `draw_grid`, `finish`; `(orbit, window, center) = Orbit::auto(lbnd, ubnd)`; `svg = project_svg(&scene, &orbit, &window, center, width, height, page_look)` where `project_svg` builds the `SvgGrf` with the Global Constraints' options and calls `project_scene`. `PlotResult` gains `scene: Option<Scene3d>` with `pub struct Scene3d { scene: Scene, window: Window, center: [f32; 3], auto: Orbit }`.
- **Keeping the scene** (`src/wasm.rs`): `thread_local! { static LAST: RefCell<Option<Scene3d>> }` set by `plot` from the result (cleared on a 2-D result); `PlotOutput` gains `is_3d() -> bool` and `orbit() -> Option<Box<[f64]>>` (`[azimuth, elevation, zoom = 1, perspective as 0/1]`); a new `#[wasm_bindgen] fn project(azimuth: f64, elevation: f64, zoom: f64, perspective: bool, width: f64, height: f64, page_look: bool) -> ProjectOutput` with `svg() -> Option<String>` and `error() -> Option<String>` ("no 3-D scene has been plotted" when empty); the orbit built with `Orbit`'s clamps at the auto distance; the kept window is scaled by `zoom` (`Window::scaled`, the factor clamped to 0.2 to 10) in both perspective and orthographic views, so the camera on the wire is `(azimuth, elevation, zoom, perspective)` and `zoom` is not a distance.
- **Aspect**: the binding sizes the SVG to the window's aspect ratio within the requested `width × height`, the largest centered box of that aspect, and gives `SvgOptions` and `ProjectOptions` that box's size, as the egui demo draws into the largest centered sub-rect of its panel.
- **Native API for tests** (`lib.rs`): `pub fn project_kept(…)` is wasm-only, but `pub fn project_svg(scene3d: &Scene3d, orbit: &Orbit, width, height, page_look) -> Result<String, String>` is native and tested.
- **Page** (`web/plotter/`): `plotter.js` reads `is3d` and `orbit` from the reply; keeps `view = { auto, current }`; for 3-D results attaches `pointerdown`/`pointermove`/`pointerup` (with `setPointerCapture`) and `wheel` (`passive: false`) on `#grid` (the `<img>` keeps working as the drawing surface; the container takes the events): drag → azimuth −0.5°/px, elevation +0.5°/px; wheel → `zoom` × 1.1 per notch, scrolling up dividing it (zooming in), clamped to 0.2 to 10; double-click or "Reset view" → the auto orbit; a "Perspective" checkbox; each change posts `{ id, project: [az, el, zoom, perspective, width, height, true] }` to the Worker, no debounce, stale replies dropped by a separate `projectInFlight.id`; `redraw`'s `stopWorker` is not used for projections. `worker.js` handles `message.project` by calling `plotter.project(...)` and replying `{ id, svg, error }`. `index.html` gains the camera controls (hidden unless 3-D); `plotter.css` their layout. `examples.txt` gains `== CUBE` with `wcsconv/inputs/skyspec3d.head`'s cards; `README.md` says nine examples and describes the 3-D mode.
- **Fixtures and pins**: the C probe `tools/oracle_fixtures/fits_plotter_probe.c` regenerates `tests/fixtures/cube.{fits,ast,svg}` (its SVG is C's 2-D error text, because C's 2-D `astPlot` refuses the 3-D Frame); the native test compares `fits` and `ast` with the probe's and the SVG with `project_svg`'s own output at the auto camera (byte for byte: same code), recording in `PLOTTER_EXCLUDED` nothing; `outputs_match_the_c_library` asserts 18; `the_examples_file_has_the_nine_examples`; `tools/plotter_smoke.mjs` requires 9 and adds a `project` round trip after the cube.
- **Records.** Spec: stage 6 done; "Calls made by Claude": orbit parameters on the wire (not eye/target), the one-`plot`-plus-`project` request shape, the drag and wheel defaults, the container-level pointer handling over the `<img>`, the cube example's unit cube (not the oracle row's −1..1 box), the 3-D path's own `SvgOptions`. `docs/superpowers/specs/2026-11-21-wasm-fits-plotter-design.md`: a short "3-D headers" paragraph. `PLAN.md`: the Plot3D row stage 6 done (the WebGL follow-on remains the open ticket). `CHANGELOG.md`: none (unpublished crates), unless `starlink-ast` changed.

---

### Task 1: The binding's 3-D branch (native)

**Files:** Modify `crates/ast-plotter-wasm/src/lib.rs`; Test `crates/ast-plotter-wasm/tests/test_plotter.rs`; `web/plotter/examples.txt` (the cube); `tools/oracle_fixtures/fits_plotter_probe.c` regenerated fixtures `tests/fixtures/cube.{fits,ast,svg}`.

- [ ] **Step 1: Failing tests**: `cube_is_3d_and_renders_at_the_auto_camera` (`plot` of the cube example gives `scene.is_some()`, a non-empty SVG with `<polyline` and `<text` elements); `cube_svg_equals_the_projectors` (the result's SVG equals `project_svg(&scene3d, &scene3d.auto, 600, 600, true)` byte for byte); `naxis_3_with_a_2d_frame_stays_2d` (a header with `NAXIS = 3` whose WCS has two axes: `scene.is_none()`, the 2-D SVG); `outputs_match_the_c_library` asserts 18 with the cube's `fits` and `ast` against the probe (its `svg` fixture is C's error and is not compared for the cube: the SVG comparison is the previous test); `the_examples_file_has_the_nine_examples`; `the_svg_keeps_the_windows_aspect` (a 600 × 600 request for a window wider than it is tall gives an SVG 600 wide and less tall, of the window's aspect).
- [ ] **Step 2: Run** `cargo test -p ast-plotter-wasm` — FAIL. **Step 3: Implement** the branch, `Scene3d`, `project_svg`; add `== CUBE` to `examples.txt`; rebuild the probe (`tools/oracle_fixtures/`'s recipe for `fits_plotter_probe`) and regenerate the cube fixtures. **Step 4: Run** — PASS. **Step 5:** fmt, clippy. **Commit** `Plot a 3-D FITS header as a Plot3D in the browser binding`.

### Task 2: Keeping the scene and `project` in wasm

**Files:** Modify `crates/ast-plotter-wasm/src/wasm.rs`, `src/lib.rs` (shared helpers); tests in `tests/test_plotter.rs` for the native parts and a wasm32 clippy build.

- [ ] **Step 1: Failing tests** (native): `project_after_a_2d_plot_is_an_error` (through a native twin of the thread-local logic exposed under `cfg(test)` or a small native `Kept` type the wasm module wraps); `project_clamps_the_orbit` (elevation 95 → 89; zoom 0 → 0.2 and 100 → 10).
- [ ] **Step 2: Run** — FAIL. **Step 3: Implement** `LAST`, `is_3d`, `orbit`, `project`, `ProjectOutput`. **Step 4: Run** — PASS; `cargo clippy -p ast-plotter-wasm --target wasm32-unknown-unknown --features smoke-test` if the target is installed (else note it). **Step 5:** fmt. **Commit** `Re-project the kept 3-D scene from the browser`.

### Task 3: The page

**Files:** Modify `web/plotter/{index.html,plotter.js,worker.js,plotter.css,README.md}`, `tools/plotter_smoke.mjs`.

- [ ] **Step 1:** Extend `plotter_smoke.mjs`: nine examples; after the cube, a `project` message gives an SVG; two concurrent projections reply with their own ids (the smoke test drives `worker.js` in Node, which has no stale-reply logic, so the drop in `plotter.js` is checked by eye: drag fast, then stop, and the picture settles on the last view). Run `tools/build_plotter.sh --smoke` — FAIL (or report that the wasm toolchain is absent and proceed with the page changes, leaving the smoke run to CI or the user).
- [ ] **Step 2: Implement** the page as the Decisions give it. **Step 3:** `tools/build_plotter.sh --smoke` — PASS where runnable; `tools/build_plotter.sh` produces `target/plotter/fits-plotter.html`. **Commit** `Turn a 3-D grid in the browser by re-projecting its recorded scene`.

### Task 4: Finish

- [ ] **Step 1:** `cargo test -p ast-plotter-wasm`, `cargo test -p starlink-ast` (default), `cargo test -p ast-plot-demo`, clippy, fmt, doc clean; the wasm32 clippy and smoke where runnable. **Step 2:** Records as the Decisions give them. **Step 3: Commit** `Record Plot3D stage 6 as done`. The by-eye check of the turning is the user's (open `target/plotter/fits-plotter.html`, pick CUBE, drag).

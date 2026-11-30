# Plot3D Stage 5: egui 3-D Mode Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the native egui demo draw a Plot3D grid from a Native dump or a 3-D FITS header and turn it with the mouse, re-projecting the recorded scene through the stage 4 projector.

**Architecture:** A public orbit model in `starlink-ast` (`Orbit`: azimuth, elevation, distance, perspective, about a box center) turns into a `Camera`, and back from the auto camera, so the demo and the browser page share one definition. The demo gains a 3-D case kind read from the oracle's `plot3d/cases.txt` grid rows plus the 3-D FITS header, records each case's scene once, and re-projects it every frame onto `EguiGrf` through a thin unit-square-to-points adapter; `EguiGrf` gains `fill_polygon` and a switch for its own text blanking. Drag and wheel move the orbit; a reset returns to the auto camera. Checked by eye, as the design says; the headless egui test harness checks that a 3-D case records and projects.

**Tech Stack:** Rust 2024; `crates/ast-plot-demo` (eframe 0.32, unpublished); `starlink-ast`'s stage 4 API (`Camera`, `Window`, `Scene`, `SceneGrf3d`, `project_scene`, `ProjectOptions`, `Grf::fill_polygon`).

**Spec:** `docs/superpowers/specs/2026-11-22-plot3d-design.md`, sections "### SVG, egui and the browser page", "## Stages" (stage 5), "## Left to the builder" (the egui demo's 3-D cases). The scout's map is `/lscratch/timj/plot3d-stage56-notes.md` while it exists.

## Global Constraints

- Branch `u/timj/plot3d`, on top of stage 4 (its Tasks 2–4 must have landed: `Scene`, `SceneGrf3d`, `project_scene`, `ProjectOptions`, `Grf::fill_polygon`).
- `ast-plot-demo` is `publish = false` and not a default workspace member; it needs a desktop to run (`README.md`), so the controller cannot run it here: the by-eye check is the user's, and the headless `egui::Context::run` tests are the gate (`cargo test -p ast-plot-demo`).
- The one addition to the published `starlink-ast` is the `Orbit` model (additive, `#[non_exhaustive]` with accessors, rustdoc without C names, `CHANGELOG.md` `Unreleased` → `Added`).
- The 2-D demo behaves exactly as before: its 20 cases, `DrawingKey`, and the existing 28 tests stay (the 2-D case count assertion stays 21 with the command-line case; 3-D cases are a separate list).
- `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings`; `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps --all-features`; strip only the three conda variables for cargo (`env -u CC -u LDFLAGS -u CFLAGS`), never `env -i`.

## Review Focus

1. Dragging past the pole: an elevation of ±90° makes the up vector `(0, 0, 1)` parallel to the view and `Camera::new` fails; the orbit clamps elevation to ±89°. Task 1's `orbit_clamps_elevation`.
2. A zero or negative distance from wheel zoom: clamped to `[0.2, 10]` times the auto distance. Task 1's `orbit_clamps_distance`.
3. Resizing the window must not re-record the scene, only re-project it. Task 3's `resize_reprojects_without_rerecording`.
4. A 3-D FITS header whose current Frame has three axes but whose base pixel box comes from `NAXIS1..3`: the cube case uses the header's `NAXIS` values, 100 when absent. Task 3's `cube_case_uses_naxis_for_its_base_box`.
5. The orthographic view: distance does not change an orthographic picture, so wheel zoom scales the window instead. Task 1's `orthographic_zoom_scales_the_window`.

## Decisions

- **`Orbit`** (`crates/starlink-ast/src/grf/camera.rs`, public): `pub struct Orbit { azimuth: f32 /* degrees, about +z, 0 along +x */, elevation: f32 /* degrees above the x–y plane */, distance: f32, perspective: bool }`, `#[non_exhaustive]`, `Clone, Copy, Debug, PartialEq`, accessors and `with_*` setters that clamp (`elevation` to `[−89, 89]`, `distance` to `> 0`); `pub fn camera(&self, center: [f32; 3]) -> AstResult<Camera>`: `eye = center + distance × (cos el cos az, cos el sin az, sin el)`, up `(0, 0, 1)`, screen `distance` when perspective else `0.0`; `pub fn from_camera(camera: &Camera, center: [f32; 3]) -> Orbit` (the inverse from `eye − center`, perspective when `screen_distance() != 0`); `pub fn auto(lbnd: [f32; 3], ubnd: [f32; 3]) -> AstResult<(Orbit, Window, [f32; 3])>` wrapping `Camera::auto` and returning the orbit, the fitted window and the center. Zooming an orthographic view: `Window::scaled(&self, factor: f32) -> Window` about its center (public, on `Window`).
- **`EguiGrf`** (`crates/ast-plot-demo/src/grf.rs`): `fill_polygon` paints `Shape::convex_polygon` in the background color; a `erase_under_text: bool` field (default true, `set_erase_under_text`) gates the galley-box blanking in `text`. `UnitGrf<'a> { inner: &'a mut EguiGrf, width: f32, height: f32 }` in `grf.rs` implements `Grf` by scaling the point coordinates `x × width`, `y × height` on `line`, `mark`, `text`, `text_extent` (and back on the returned box) and `fill_polygon`; the text `up` vector is passed through unchanged, because `project_scene` hands it over as a direction in page pixels whose angle the backend reads on the page (the stage 4 ruling on `Grf::text`'s contract), so scaling it would turn labels wrongly in a non-square rect; forwards `char_height` divided by the sizes, `scales`, `attr`, `cap`; used only by the 3-D path.
- **3-D cases** (`crates/ast-plot-demo/src/cases3d.rs`): `DemoCase3d { name, input: Input3d, attr, gbox: [f32; 6], bbox: [f64; 6] }` with `Input3d::{Native(&'static str), Fits(&'static str)}`; the list is the grid-only rows of `include_str!("…/fixtures/plot3d/cases.txt")` whose input is embedded (`programs/testplot3d/plot3d-test1.ast`, `plot3d/inputs/frame3d.ast`, `wcsconv/inputs/skyspec3d.head`), filtered to rows whose actions are exactly `grid`, each with its `attr`, box and bbox; plus a `cube` case named "3-D FITS header (cube)" built from `skyspec3d.head` with the page's unit cube `[0, 0, 0, 1, 1, 1]` and bbox from `NAXIS1..3` (0.5 to n + 0.5; 100 when absent). `build_plot3d(case, attr) -> Result<Plot3D, String>` (a `.head` through `FitsChan::from_header` and `read()`, a Native input through `from_native_string`, then `Plot3D::new` and `set_attributes`). `record_scene(case, attr) -> Result<Scene, String>` through `SceneGrf3d::new()` (scale 200) and `draw_grid`.
- **Drawing and caching** (`app.rs`): `SceneKey { case, attr }` → `Scene` cached; `ViewKey { scene_key, orbit, window, rect, pixels_per_point, colors }` → `Vec<Shape>` cached; `draw_scene(ctx, rect, scene, orbit, window, center, fg, bg) -> Result<Vec<Shape>, String>` builds `EguiGrf` with blanking off, wraps it in `UnitGrf` over the rect's size, and calls `project_scene(scene, &orbit.camera(center)?, &window, &mut unit, &ProjectOptions { page_width: rect.width() as u32, page_height: rect.height() as u32, erase: true })`. The window is the auto camera's `Window` kept fixed while orbiting (refitting per frame would rescale every drag), scaled for orthographic zoom.
- **Input** (`app.rs`): the central rect allocated with `Sense::drag()`; `drag_delta()` → azimuth −0.5°/px horizontally, elevation +0.5°/px vertically; while hovered `smooth_scroll_delta.y` → distance × 1.1 per 50 points (perspective) or window scale (orthographic), distance clamped to `[0.2, 10]` × the auto distance; a "Reset view" button restoring the auto orbit and window; a "Perspective" checkbox; repaint requested only on change. The 2-D path is untouched.
- **Records.** Spec: stage 5 done; "Calls made by Claude": the `Orbit` model and its defaults (0.5°/px, ×1.1 per notch, ±89°, `[0.2, 10]`×), the window held fixed while orbiting, egui's 12-point base font against the SVG's 14 pixels (slightly smaller text by eye), the unit-square adapter. `crates/ast-plot-demo/README.md`: the 3-D cases and controls. `PLAN.md`: the Plot3D row stage 5 done. `CHANGELOG.md`: `Orbit`, `Window::scaled`.

---

### Task 1: `Orbit` in `starlink-ast`

**Files:** Modify `crates/starlink-ast/src/grf/camera.rs`, `grf/mod.rs` (re-export); Test `crates/starlink-ast/tests/test_grf3d.rs`.

- [ ] **Step 1: Failing tests**: `orbit_round_trips_the_auto_camera` (`Orbit::auto([−1; 3], [1; 3])` gives azimuth ≈ 35.54°, elevation ≈ 30.2°, distance ≈ 6.965 within 1e-3, perspective true; `orbit.camera(center)` has the same eye as `Camera::auto`'s within 1e-6); `orbit_clamps_elevation` (`with_elevation(95.0)` reads 89.0 and `camera` succeeds); `orbit_clamps_distance` (`with_distance(0.0)` keeps a positive distance); `orthographic_zoom_scales_the_window` (`Window::scaled(2.0)` doubles each range about the same center).
- [ ] **Step 2: Run** `cargo test -p starlink-ast --test frames test_grf3d::` — FAIL to compile. **Step 3: Implement.** **Step 4: Run** — PASS. **Step 5:** fmt, clippy, doc; `CHANGELOG.md`. **Commit** `Add an orbit model for the 3-D camera`.

### Task 2: `EguiGrf`'s polygon fill, blanking switch and unit adapter

**Files:** Modify `crates/ast-plot-demo/src/grf.rs`; its tests.

- [ ] **Step 1: Failing tests** (headless `egui::Context::run`): `fill_polygon_paints_a_background_polygon` (one `Shape::Path`/convex polygon in the background color with the given points in screen coordinates); `blanking_can_be_switched_off` (`set_erase_under_text(false)`: `text` adds no background shape before the text); `unit_grf_scales_to_the_rect` (`UnitGrf` over 200 × 100 maps `(0.5, 0.5)` to the rect's center; `text_extent` returns unit coordinates); `unit_grf_passes_the_up_vector_unscaled` (a text with up `[−3.0, 4.0]` through `UnitGrf` over 200 × 100 reaches `EguiGrf` with up `[−3.0, 4.0]`, so the rotation is the same as through `EguiGrf` directly).
- [ ] **Step 2: Run** `cargo test -p ast-plot-demo` — FAIL. **Step 3: Implement.** **Step 4: Run** — PASS (the existing 12 `grf.rs` tests unchanged). **Step 5:** fmt, clippy. **Commit** `Let the egui backend blank under projected text and draw in unit coordinates`.

### Task 3: 3-D cases, the scene cache and projection

**Files:** Create `crates/ast-plot-demo/src/cases3d.rs`; modify `src/lib.rs`, `src/app.rs`; tests in those files.

- [ ] **Step 1: Failing tests**: `cases3d_has_the_grid_rows_and_the_cube` (every grid-only row of `plot3d/cases.txt` whose input is embedded, plus `cube`; count asserted against the file read at test time); `cube_case_uses_naxis_for_its_base_box` (`[0.5, 0.5, 0.5, 100.5, 100.5, 100.5]`); `a_3d_case_records_a_scene` (`record_scene(test1)` has as many `Polyline` items as `G3DLine` lines in `fixtures/plot3d/expected/test1.log`); `projecting_a_scene_gives_shapes` (non-empty `Vec<Shape>` at the auto orbit in a 600 × 400 rect); `resize_reprojects_without_rerecording` (two rects, one `SceneKey` hit, two `ViewKey` misses); the 2-D `cases.len() == 21` test unchanged.
- [ ] **Step 2: Run** — FAIL. **Step 3: Implement** as the Decisions give it. **Step 4: Run** — PASS. **Step 5:** fmt, clippy. **Commit** `Record and project the demo's 3-D cases`.

### Task 4: The 3-D view's controls

**Files:** Modify `crates/ast-plot-demo/src/app.rs`; tests.

- [ ] **Step 1: Failing tests** (pure functions): `drag_turns_the_orbit` (a 100 × 40 px drag changes azimuth by −50° and elevation by +20°); `wheel_zooms_in_perspective_and_scales_in_orthographic`; `reset_restores_the_auto_view`.
- [ ] **Step 2: Run** — FAIL. **Step 3: Implement**: the case menu with a "3-D" group, `Sense::drag()` on the central rect, the wheel, "Reset view", "Perspective". **Step 4: Run** — PASS; `cargo test -p ast-plot-demo` all green. **Step 5:** fmt, clippy. **Commit** `Turn the demo's 3-D grid with the mouse`.

### Task 5: Finish

- [ ] **Step 1:** `cargo test -p ast-plot-demo`, `cargo test -p starlink-ast` (default features), clippy, fmt, doc: clean. **Step 2:** Records as the Decisions give them. **Step 3: Commit** `Record Plot3D stage 5 as done`. The by-eye check (`cargo run -p ast-plot-demo --release`) is the user's; say so in the hand-over.

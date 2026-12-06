# Demo Zoom and Pan Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the egui demo's STC-S sky view zoom about the mouse pointer with the wheel, pan by dragging and reset on a double-click, so the smallest MOC cells can be inspected.

**Architecture:** The cached drawing is left as it is; each frame its shapes are mapped point-wise through `p' = c + zoom * (p - c) + pan`, with `c` the panel's center, and painted clipped to the panel, so stroke widths, radii and font sizes keep their screen size.
The view state is a zoom factor and a pan offset in panel points held in `DemoApp`, changed by the panel's drag and wheel responses through two pure functions, and reset when another case is chosen.
The pure functions, the shape mapper and the status suffix live in a new module with unit tests; the app wires them in and has one frame test.

**Tech Stack:** Rust 2024, egui 0.32.3 / eframe 0.32 / epaint 0.32.3 (already dependencies of `ast-plot-demo`).

**Spec:** `docs/superpowers/specs/2026-12-06-demo-zoom-pan-design.md`

## Global Constraints

- Never push to a remote; never `git add -A`; stage files by name; never stage the submodule gitlink `reference/starlink-ast`; never commit `docs/perf/2026-10-29-linux-x86_64-native.tsv`, `roman-linux.txt`, build directories or `.superpowers/`.
- Before every commit: `cargo fmt --all`; `"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings`; commit with `SKIP=cargo-clippy`; every commit message ends with the two lines `Generated with AI` and `Co-Authored-By: SLAC AI` as separate paragraphs.
- `crates/ast-plot-demo/Cargo.toml` gains no dependency; egui stays at 0.32.3.
- Zoom: 1.1-fold per 50 points of wheel, factor clamped to 1 to 50, about the pointer (the point under the pointer stays fixed).
- Pan: clamped to `(zoom - 1)` times half the panel size on each axis, so it is 0 at factor 1.
- The map is `p' = c + zoom * (p - c) + pan` for positions only; stroke widths, radii, corner radii and font sizes are untouched; the painter is clipped to the panel.
- Status suffix: `; zoom N.N×` appended to a non-empty status, `zoom N.N×` alone when the status is empty, nothing at factor 1 (`{zoom:.1}`).
- The view survives order, layer and attribute changes and resets when another case is chosen; the 3-D view and the plain 2-D grid cases are unchanged.
- Every new source file opens with the two `Copyright 2026 Association of Universities for Research in Astronomy (AURA)` and `SPDX-License-Identifier: LGPL-3.0-or-later` comment lines; public items carry doc comments; prose documents use one sentence per line and American English spelling.

## Review Focus

1. Wheeling out past 1 must clamp the factor at 1 and snap the pan to zero, so the whole picture sits centered again (Task 1 `zooming_back_out_to_one_recenters`).
2. Dragging far must stop at the picture's edge, never leaving the panel blank (Task 1 `a_pan_stops_at_the_picture_edge`).
3. With the MOC off the status is otherwise empty, and a zoom must still show as `zoom 2.0×` with no dangling separator (Task 1 `the_status_names_the_zoom_when_it_is_not_one`).
4. A zoomed picture spills past the panel and must not paint over the side panel or the status bar (Task 2 `a_zoomed_sky_view_scales_the_cells_and_names_the_factor` checks the clip).
5. Picking another case while zoomed shows the new case whole, while an order change keeps the view (Task 2 `selecting_a_case_resets_the_sky_view_and_an_order_change_keeps_it`).

---

### Task 1: The sky view state, its gestures and the shape map

**Files:**
- Create: `crates/ast-plot-demo/src/sky_view.rs`
- Modify: `crates/ast-plot-demo/src/lib.rs:21-22` (declare `pub mod sky_view;` between `sky_plot` and `stcs_view`)
- Modify: `crates/ast-plot-demo/src/app.rs:127-128,147-149` (the 3-D `zoom` reads the step constants from the new module)
- Test: unit tests in `crates/ast-plot-demo/src/sky_view.rs`

**Interfaces:**
- Consumes: `egui::{Pos2, Vec2, Rect}`, `egui::epaint::Shape`.
- Produces, all `pub` in `sky_view`:
  - `pub const ZOOM_STEP: f32 = 1.1;`, `pub const POINTS_PER_ZOOM_STEP: f32 = 50.0;`, `pub const ZOOM_RANGE: (f32, f32) = (1.0, 50.0);`
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct SkyView { pub zoom: f32, pub pan: Vec2 }` with `Default` giving zoom 1.0 and pan `Vec2::ZERO`.
  - `pub fn zoomed(view: SkyView, scroll: f32, pointer: Pos2, panel: Rect) -> SkyView`
  - `pub fn panned(view: SkyView, delta: Vec2, panel: Rect) -> SkyView`
  - `pub fn map_pos(view: SkyView, center: Pos2, p: Pos2) -> Pos2`
  - `pub fn map_shape(view: SkyView, center: Pos2, shape: &Shape) -> Shape`
  - `pub fn status_with_zoom(status: &str, zoom: f32) -> String`

- [ ] **Step 1: Write the failing tests**

In a `#[cfg(test)] mod tests` at the end of `sky_view.rs`, with `const PANEL: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0))` (center 400, 300) and a helper `fn close(a: Pos2, b: Pos2) -> bool` at 1e-3:

```rust
#[test]
fn a_zoom_about_a_point_keeps_it_fixed() {
    let pointer = Pos2::new(200.0, 150.0);
    let view = zoomed(SkyView::default(), 50.0, pointer, PANEL);
    assert!((view.zoom - 1.1).abs() < 1e-6);
    assert!(close(view.pan.to_pos2(), Pos2::new(20.0, 15.0)));
    assert!(close(map_pos(view, PANEL.center(), pointer), pointer));
    // A second zoom about another pointer holds the picture point that was
    // under it, which the first zoom had moved.
    let pointer = Pos2::new(700.0, 500.0);
    let center = PANEL.center();
    let under = center + (pointer - center - view.pan) / view.zoom;
    let view = zoomed(view, 50.0, pointer, PANEL);
    assert!(close(map_pos(view, center, under), pointer));
}

#[test]
fn fifty_points_zoom_by_one_step_and_the_range_clamps() {
    let center = PANEL.center();
    let mut view = SkyView::default();
    for _ in 0..10 {
        view = zoomed(view, 50.0, center, PANEL);
    }
    assert!((view.zoom - 1.1f32.powi(10)).abs() < 1e-4);
    assert_eq!(view.pan, Vec2::ZERO);
    assert_eq!(zoomed(view, 50_000.0, center, PANEL).zoom, 50.0);
    assert_eq!(zoomed(SkyView::default(), -50.0, center, PANEL), SkyView::default());
}

#[test]
fn zooming_back_out_to_one_recenters() {
    let view = zoomed(SkyView::default(), 50.0, Pos2::ZERO, PANEL);
    assert!(close(view.pan.to_pos2(), Pos2::new(40.0, 30.0)));
    let view = zoomed(view, -100.0, PANEL.center(), PANEL);
    assert_eq!(view, SkyView::default());
}

#[test]
fn a_pan_stops_at_the_picture_edge() {
    let view = SkyView { zoom: 2.0, pan: Vec2::ZERO };
    let view = panned(view, Vec2::new(10_000.0, -10_000.0), PANEL);
    assert_eq!(view.pan, Vec2::new(400.0, -300.0));
    assert_eq!(panned(SkyView::default(), Vec2::new(10.0, 10.0), PANEL), SkyView::default());
    let view = panned(SkyView { zoom: 2.0, pan: Vec2::ZERO }, Vec2::new(-5.0, 7.0), PANEL);
    assert_eq!(view.pan, Vec2::new(-5.0, 7.0));
}

#[test]
fn the_map_moves_positions_and_keeps_widths() {
    // view zoom 2, pan (10, 0), center (400, 300): p' = c + 2 (p - c) + pan.
    // (100, 100) -> (-190, -100); (500, 400) -> (610, 500); (100, 400) -> (-190, 500).
    ...
}

#[test]
fn the_status_names_the_zoom_when_it_is_not_one() {
    assert_eq!(status_with_zoom("Order 8: 1 cell", 1.0), "Order 8: 1 cell");
    assert_eq!(status_with_zoom("Order 8: 1 cell", 2.0), "Order 8: 1 cell; zoom 2.0×");
    assert_eq!(status_with_zoom("", 2.0), "zoom 2.0×");
    assert_eq!(status_with_zoom("", 1.1f32.powi(10)), "zoom 2.6×");
    assert_eq!(status_with_zoom("", 1.0), "");
}
```

`the_map_moves_positions_and_keeps_widths` builds, with `p1 = (100, 100)`, `p2 = (500, 400)`, `p3 = (100, 400)`, `stroke = Stroke::new(1.5, Color32::RED)` and `expect(p) = map_pos(view, center, p)`, one shape of each kind and asserts on `map_shape(view, center, &shape)`:

- `Shape::line_segment([p1, p2], stroke)`: a `LineSegment` whose points are `expect(p1)`, `expect(p2)` and whose stroke width is 1.5.
- `Shape::circle_stroke(p1, 3.0, stroke)`: a `Circle` centered at `expect(p1)` with radius 3.0.
- `Shape::closed_line(vec![p1, p2, p3], stroke)`: a `Path` with the three mapped points, `closed` true, stroke width 1.5.
- A rect stroke over `Rect::from_min_max(p1, p2)` (`Shape::rect_stroke` with corner radius 0 and `StrokeKind::Outside`): a `Rect` whose `rect` is `Rect::from_min_max(expect(p1), expect(p2))`, stroke width 1.5, `corner_radius` unchanged.
- A `Mesh` with the three colored vertices and one triangle, through `Shape::mesh`: a `Mesh` whose vertex positions are the three mapped points, indices unchanged.
- `Shape::Text(TextShape::new(p1, galley, Color32::WHITE))` with a galley from `egui::Context::default().fonts(|f| f.layout_no_wrap("Dec".to_owned(), FontId::default(), Color32::WHITE))`: a `Text` at `expect(p1)` whose galley is the same `Arc` (`Arc::ptr_eq`).
- `Shape::Vec(Shape::dashed_line(&[p1, p2], stroke, 4.0, 2.0))`: a `Vec` of the same length whose first inner `LineSegment` starts at `expect(p1)`.
- `Shape::Noop`: `Shape::Noop`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo sky_view::`
Expected: compile error, `sky_view` has no items.

- [ ] **Step 3: Implement `sky_view.rs`**

Module doc: the view of the STC-S sky picture, zoom about the pointer and pan, applied to painted shapes point by point.
`zoomed`: the new factor is `(view.zoom * ZOOM_STEP.powf(scroll / POINTS_PER_ZOOM_STEP)).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1)`; the picture point under the pointer is `c + (pointer - c - view.pan) / view.zoom`, and the pan that keeps it under the pointer at the new factor is `offset - (zoom / view.zoom) * (offset - view.pan)` with `offset = pointer - panel.center()`; then clamp the pan.
`panned`: `view.pan + delta`, clamped.
The clamp (a private helper) limits each axis of the pan to `±(zoom - 1.0) * panel.size() / 2.0`.
`map_pos`: `center + view.zoom * (p - center) + view.pan`.
`map_shape`: a `match` over every `Shape` variant (`Noop`, `Vec`, `Circle`, `Ellipse`, `LineSegment`, `Path`, `Rect`, `Text`, `Mesh`, `QuadraticBezier`, `CubicBezier`, `Callback`) mapping only positions: `Vec` recurses; `Circle`/`Ellipse` map the center; `LineSegment`, `Path`, `QuadraticBezier` and `CubicBezier` map their points; `Rect` maps `rect.min` and `rect.max`; `Text` maps `pos`; `Mesh` builds a new `Mesh` with the vertices' `pos` mapped and the indices cloned (`Shape::Mesh` holds an `Arc<Mesh>`); `Callback` maps its `rect`.
Write the match without a wildcard arm if the enum allows it, so a new variant fails to compile instead of painting unmapped; if `Shape` is `#[non_exhaustive]`, the wildcard arm clones the shape and a comment says so.
`status_with_zoom`: `format!("{status}; zoom {zoom:.1}×")`, `format!("zoom {zoom:.1}×")` for an empty status, `status.to_owned()` when `zoom == 1.0`.
In `app.rs`, delete the `POINTS_PER_ZOOM_STEP` constant at line 128 and have the 3-D `zoom` at line 147 use `sky_view::POINTS_PER_ZOOM_STEP` and `sky_view::ZOOM_STEP` in place of its `1.1f32` literal; the 3-D `ZOOM_RANGE` stays as it is.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo`
Expected: all tests pass, including the existing app tests.

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
cargo doc -p ast-plot-demo --no-deps
git add crates/ast-plot-demo/src/sky_view.rs crates/ast-plot-demo/src/lib.rs crates/ast-plot-demo/src/app.rs
SKIP=cargo-clippy git commit -m "Add the sky view state, its zoom and pan and the shape map for the demo"
```

---

### Task 2: Wire the view into the STC-S panel, the status line and the README

**Files:**
- Modify: `crates/ast-plot-demo/src/app.rs:372-399` (the `sky_view: SkyView` field), `:414-431` (`with_case` initializes it), `:454-464` (`select_stcs` resets it), `:661-664` (status suffix), `:734-741` (gestures, mapped and clipped painting)
- Modify: `crates/ast-plot-demo/README.md:44` (gestures paragraph after the side-panel sentence) and `:61-62` (status line example)
- Test: the `tests` module of `crates/ast-plot-demo/src/app.rs`

**Interfaces:**
- Consumes from Task 1: `sky_view::{SkyView, zoomed, panned, map_shape, status_with_zoom}` with the signatures above.
- Produces: `DemoApp.sky_view: SkyView` (private, like its neighbors).

- [ ] **Step 1: Write the failing tests**

In `app.rs`'s `tests` module, with a helper `fn mesh_vertices(output: &egui::FullOutput) -> Vec<(Pos2, Rect)>` returning every vertex position of every `Shape::Mesh` in `output.shapes` in order, paired with the shape's `clip_rect`:

```rust
#[test]
fn selecting_a_case_resets_the_sky_view_and_an_order_change_keeps_it() {
    let mut app = polygon_app();
    let index = app.selected_stcs.unwrap();
    let zoomed_in = SkyView { zoom: 3.0, pan: Vec2::new(5.0, -5.0) };
    app.sky_view = zoomed_in;
    app.moc.order = 9;
    app.order_edit = 9;
    update(&mut app);
    assert_eq!(app.sky_view, zoomed_in, "an order change keeps the view");
    app.select_stcs(index);
    assert_eq!(app.sky_view, SkyView::default(), "choosing a case resets it");
}

#[test]
fn a_zoomed_sky_view_scales_the_cells_and_names_the_factor() {
    let mut app = polygon_app();
    app.moc = MocSettings { on: true, order: 8, min_equals_max: true, cds: false };
    let plain = mesh_vertices(&update(&mut app));
    // Zoom 4 so the picture spills well past the panel on every side.
    let view = SkyView { zoom: 4.0, pan: Vec2::new(10.0, 0.0) };
    app.sky_view = view;
    let output = update(&mut app);
    let zoomed = mesh_vertices(&output);
    assert!(!plain.is_empty());
    assert_eq!(plain.len(), zoomed.len());
    // Solve the panel center from the first pair: p' = c + zoom (p - c) + pan.
    let (p, _) = plain[0];
    let (q, clip) = zoomed[0];
    let center = ((view.zoom * p.to_vec2() + view.pan - q.to_vec2()) / (view.zoom - 1.0)).to_pos2();
    assert!(Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0)).contains(center), "{center:?}");
    for (&(p, _), &(q, c)) in plain.iter().zip(&zoomed) {
        let expected = center + view.zoom * (p - center) + view.pan;
        assert!((q - expected).length() < 0.01, "{p:?} -> {q:?}, expected {expected:?}");
        assert_eq!(c, clip, "every cell is clipped to the panel");
    }
    assert!(zoomed.iter().any(|(q, c)| !c.contains(*q)), "the zoomed picture spills past the clip");
    assert!(clip.width() < 1000.0 && clip.height() < 700.0, "the clip is the panel, not the screen: {clip:?}");
    let texts = texts(&output);
    assert!(texts.iter().any(|t| t.starts_with("Order 8: 154 cells") && t.ends_with("; zoom 4.0×")), "{texts:?}");
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo app::tests::selecting_a_case_resets app::tests::a_zoomed_sky_view`
Expected: compile error, `DemoApp` has no field `sky_view`.

- [ ] **Step 3: Wire the view into `app.rs`**

- Field `/// The zoom and pan of the STC-S sky picture.` `sky_view: SkyView` in `DemoApp`, initialized to `SkyView::default()` in `with_case`, and set back to `SkyView::default()` in `select_stcs`.
- In `update`'s STC-S branch (line 734), before the drawing: `let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());`; on `response.double_clicked()` reset the view; on a non-zero `response.drag_delta()` apply `panned(self.sky_view, delta, rect)`; when `response.hovered()` and `ui.input(|i| i.smooth_scroll_delta.y)` is non-zero and `ui.input(|i| i.pointer.hover_pos())` is `Some(pointer)`, apply `zoomed(self.sky_view, scroll, pointer, rect)`.
- Copy `let view = self.sky_view; let center = rect.center();` before the `self.stcs_drawing(...)` call (the call borrows `self` mutably), then paint `Ok(drawing)` with `ui.painter().with_clip_rect(rect).extend(drawing.shapes.iter().map(|s| map_shape(view, center, s)))`.
- The `Err(message)` arm places the message with `ui.put(rect, egui::Label::new(text))` as the 3-D branch at line 697 does, since the allocation moved the cursor past the rect; the existing test `a_document_that_fails_to_read_shows_the_reader_message` still passes.
- In the status panel (line 662) compute `let status = status_with_zoom(&drawing.status, self.sky_view.zoom);` and show it when non-empty.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo`
Expected: all tests pass.

- [ ] **Step 5: Document the gestures in the README**

After line 44 (`The right side panel shows the document's STC-S text and the reader's warnings.`) add a paragraph, one sentence per line:

> Over the picture, the mouse wheel zooms about the pointer, 1.1-fold per 50 points, from 1 to 50 times; dragging pans, no further than the picture's edge; a double-click shows the whole picture again.
> The view keeps through order, layer and attribute changes and resets when another case is chosen.
> The grid's labels move with the picture rather than being laid out again, so zoomed in they drift off the window with the grid's edges.
> When the factor is not 1 the status line ends with it, `zoom 4.0×`, and with the MOC off the line shows the factor alone.

Then in the status line paragraph (line 62, after the `CDS bracket` clause sentence) add: `The `zoom` clause is present when the picture is zoomed.`

- [ ] **Step 6: Format, lint, commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
cargo doc -p ast-plot-demo --no-deps
git add crates/ast-plot-demo/src/app.rs crates/ast-plot-demo/README.md
SKIP=cargo-clippy git commit -m "Zoom and pan the demo's STC-S sky view with the wheel and the mouse"
```

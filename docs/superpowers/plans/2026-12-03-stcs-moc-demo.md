# STC-S and MOC Demo Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an "STC-S" case group to `ast-plot-demo` that draws each corpus document's sky region on a grid, AST's Moc of it cell by cell at a chosen order from AST's own HEALPix geometry, and the CDS MOC of the corpus beside it, with the MOC text copyable for Aladin and printable from the command line.

**Architecture:** One library addition, `Moc::cell_boundary`, exposes the sky boundary of a HEALPix cell through the private grid machinery the Moc's boundary mesh already uses. In the demo, `cases_stcs.rs` turns the corpus into cases and picks each document's sky Region, `sky_plot.rs` synthesizes an ICRS FITS header from the region's extent and builds the Plot, `moc_layer.rs` builds the Moc and turns its cells into graphics-space polygons with the seam rule, and `app.rs` wires the controls, the side panel and the status line. Every geometric number in the picture comes from `starlink-ast`; the CDS crates are touched by no demo code.

**Tech Stack:** Rust 2024 (workspace MSRV; `ast-plot-demo` needs 1.89), `starlink-ast` with `attribute-strings`, `eframe`/`egui` 0.32 (already a dependency). No new dependencies in either crate; `cdshealpix` 0.10, already a dev-dependency of `starlink-ast`, is the test oracle of `cell_boundary`.

**Spec:** `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md` (approved 2026-12-03, committed as `145e7de5`). Read it first; this plan argues from it.
Where this plan corrects the spec (four places, named in Tasks 1, 3, 4 and 5), the task amends the spec in the same commit.

## Global Constraints

- The cells drawn come from `Moc::get_cell` and `Moc::cell_boundary`, transformed through the Plot's own FrameSet; no `cdshealpix`, `moc` or `stc-s` code in `ast-plot-demo` (spec, Anti-goals). `ast-plot-demo/Cargo.toml` gains no dependency.
- The fixture tree `crates/starlink-ast/tests/fixtures/` is never edited; the demo compiles its documents in with `include_str!` (spec, Constraints).
- `cell_boundary` has no C counterpart: no `#[doc(alias)]`, no `docs/audits/c-docs/ledger.tsv` row, a `CHANGELOG.md` entry under `Unreleased` / `Added` (spec, Constraints). Rendered docs cite no C file or line; provenance goes in `//` comments.
- Every new `.rs` file opens with `// Copyright 2026 Association of Universities for Research in Astronomy (AURA)` and `// SPDX-License-Identifier: LGPL-3.0-or-later` (`test_source_headers`).
- `#![warn(missing_docs)]` holds in both crates: every public item documented.
- `BAD_VALUE` (`starlink_ast::constants::BAD_VALUE`), never NaN, marks a position with no graphics coordinates; the demo tests coordinates against it, never with `is_nan`.
- Gates before every commit: `cargo fmt --all`, then the conda environment's clippy binary `"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings` (plain `cargo clippy` runs a stale driver), then `cargo test -p starlink-ast --test regions` for Task 1 and `cargo test -p ast-plot-demo` for every task; commit with `SKIP=cargo-clippy git commit ...`.
- Every commit message ends with the two lines `Generated with AI` and `Co-Authored-By: SLAC AI`, each preceded by a blank line.
- Never push; never stage `reference/starlink-ast` (the submodule pin stays `37f52a20`); add files by name, never `git add -A`; never commit `docs/perf/2026-10-29-linux-x86_64-native.tsv`, `roman-linux.txt` or `.superpowers/`.
- Prose (`README.md`, `PLAN.md`, `CHANGELOG.md`, the spec) uses one sentence per line and American spelling.
- `MinOrder` is set equal to `MaxOrder` by default when a Moc is built (spec, Constraints); `set_max_order` fixes the order for the Moc's life, so every order gets a new `Moc`.
- The demo cannot open a window on the build machine: every test runs headless, drawing through `starlink_ast::grf::LogGrf` or an `egui::Context::default()` pass as the existing tests in `app.rs` do.
- The branch is `u/timj/stcschan`, the user's branch for all STC-S work, which holds the StcsChan port this demo needs, the design commit `145e7de5` and this plan; the work is done in this checkout, not a worktree, at the user's direction, and the branch is handed to the user at the end, not merged.

## Review Focus

1. **A region spanning RA = 0.** `get_region_bounds` can return an upper RA below the lower one for a region across the meridian; the header must center on the region, not on the far side of the sky. Pinned in Task 3 (`a_region_across_ra_zero_is_centered_on_itself`).
2. **A slider order that is not the `.moc` file's order.** The CDS overlay holds one order; drawing it against a Moc at another order would show false differences. The checkbox is disabled unless the orders agree. Pinned in Task 5 (`the_cds_layer_is_offered_only_at_its_order`).
3. **A Moc rebuilt every frame.** `add_region` at order 12 on the largest region takes 0.5 s; a rebuild on every repaint freezes the window. The Moc is cached by (document, order, MinOrder flag). Pinned in Task 5 (`the_moc_is_built_once_per_key`).
4. **A region too small for the picture.** `circle-arcsec` is 0.001 degree across and `position` has no extent; a `CDELT` of zero makes an unreadable header. The extent has a floor. Pinned in Task 3 (`a_tiny_region_gets_the_minimum_extent`).
5. **A cell with no graphics position.** Under TAN a cell on the far hemisphere transforms to `BAD_VALUE`; the demo must skip it without a panic or a NaN screen position. Pinned in Task 4 (`cells_behind_a_tan_projection_are_skipped`).

## File structure

| File | Responsibility |
|---|---|
| `crates/starlink-ast/src/regions/moc.rs` | `Moc::cell_boundary` |
| `crates/starlink-ast/tests/test_moc_cell_boundary.rs` (new) | its tests against `cdshealpix`, listed in `tests/regions/main.rs` |
| `CHANGELOG.md` | the `cell_boundary` entry |
| `crates/ast-plot-demo/src/cases_stcs.rs` (new) | the corpus compiled in, `StcsCase`, `SkyDocument`, `read_sky_document`, `stcs_cases` |
| `crates/ast-plot-demo/src/sky_plot.rs` (new) | `sky_extent`, `projection_for`, `sky_header`, `build_sky_plot`, `draw_document` |
| `crates/ast-plot-demo/src/cases.rs` | `plot_from_header`, split out of `build_plot` |
| `crates/ast-plot-demo/src/moc_layer.rs` (new) | `build_moc`, `cell_polygons`, `draw_skipped_outlines`, `cell_shapes`, `read_cds_moc`, `differences`, `empty_reason`, `moc_text` |
| `crates/ast-plot-demo/src/grf.rs` | `to_screen` made public |
| `crates/ast-plot-demo/src/app.rs` | the STC-S group in the Case menu, controls, side panel, status line, Moc cache |
| `crates/ast-plot-demo/src/cli.rs`, `src/main.rs` | the `moc` subcommand |
| `crates/ast-plot-demo/src/lib.rs` | the three new modules |
| `crates/ast-plot-demo/README.md`, `PLAN.md`, `docs/superpowers/specs/2026-12-02-stcschan-design.md` | documentation |

The signatures below are the contract between tasks; a later task uses an earlier one's names as written here.

---

### Task 1: `Moc::cell_boundary`

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (after `get_cell`, about line 1160)
- Create: `crates/starlink-ast/tests/test_moc_cell_boundary.rs`
- Modify: `crates/starlink-ast/tests/regions/main.rs` (a `#[path]` module line after `mod test_moccds;`)
- Modify: `CHANGELOG.md`, `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md`

**Interfaces:**
- Consumes: the private `nested_to_xy(nested, order) -> (i32, i32)`, `HALF`, `max_npix(order)`, `MOC_MAX_ORDER`, `self.cached_mapping(order) -> AstResult<DynMapping>` (ICRS to grid; `transform(&grid, false)` maps grid to ICRS, as `make_corners` does), `reduce_turns`.
- Produces: `pub fn cell_boundary(&self, order: i32, npix: i64, points_per_edge: usize) -> AstResult<Vec<[f64; 2]>>` on `Moc`.
  The result has `4 * points_per_edge` entries of `[ra, dec]` in radians, RA in `[0, 2π)`.
  Entry `k * points_per_edge` is corner `k`, the corners at grid offsets `(-HALF, -HALF)`, `(-HALF, HALF)`, `(HALF, HALF)`, `(HALF, -HALF)` from the cell's grid position in that order (the order `make_corners` uses), and the entries after corner `k` are the points at fractions `j / points_per_edge`, `j` in `1..points_per_edge`, of the straight grid segment from corner `k` to corner `k + 1 mod 4`.
  Errors, all `ErrorCode::Invar`: `order` outside `0..=MOC_MAX_ORDER`; `npix` outside `0..=max_npix(order)`; `points_per_edge == 0`. `ErrorCode::Inter` if a point transforms to `BAD_VALUE`, as `make_corners` reports it.

The corners sit `HALF` (0.49999) of a cell from the center, as the boundary mesh's do, so that a cell's public corners and the mesh's corners for the same cell are the same numbers; this is the spec's "computed exactly as the boundary mesh computes corners today", and it is why the oracle tolerance below scales with the cell.

- [ ] **Step 1: Write the failing tests**

`crates/starlink-ast/tests/test_moc_cell_boundary.rs`, with the header comment naming the design doc; add `#[path = "../test_moc_cell_boundary.rs"] mod test_moc_cell_boundary;` to `tests/regions/main.rs` after the `test_moccds` lines.

```rust
use cdshealpix::compass_point::Cardinal;
use cdshealpix::nested;
use starlink_ast::error::ErrorCode;
use starlink_ast::regions::{CmpOperator, MOC_MAX_ORDER, Moc, Region};

/// The angular separation of two sky positions in radians.
fn separation(a: [f64; 2], b: (f64, f64)) -> f64 { /* haversine of (ra, dec) pairs */ }

/// The corners of the boundary mesh and of `cell_boundary` sit HALF = 0.49999
/// of a cell from its center, a hundred-thousandth of a cell inside the true
/// corner, so they match the true corners to a tolerance that shrinks with
/// the cell: 1e-4 radian at order 0.
fn tolerance(order: i32) -> f64 { 1.0e-4 / f64::from(1_i32 << order) }

/// The first, last and two middle cells of each facet at `order`.
fn sample(order: i32) -> Vec<i64> {
    let n = 1_i64 << (2 * order);
    let mut cells: Vec<i64> = (0..12).flat_map(|f| [f * n, f * n + n - 1, f * n + n / 2, f * n + n / 3]).collect();
    cells.sort_unstable(); cells.dedup(); cells
}

fn nearest(point: [f64; 2], oracle: &[(f64, f64)]) -> f64 {
    oracle.iter().map(|&o| separation(point, o)).fold(f64::INFINITY, f64::min)
}

#[test]
fn corners_match_cdshealpix_vertices() {
    let moc = Moc::new();
    for order in [0, 4, 8, 12] {
        for npix in sample(order) {
            let corners = moc.cell_boundary(order, npix, 1).unwrap();
            assert_eq!(corners.len(), 4);
            let oracle = nested::vertices(order as u8, npix as u64);
            for c in &corners {
                assert!(c[0] >= 0.0 && c[0] < std::f64::consts::TAU, "{order}/{npix}: ra {}", c[0]);
                let d = nearest(*c, &oracle);
                assert!(d <= tolerance(order), "{order}/{npix}: corner {c:?} is {d} from every vertex");
            }
        }
    }
}

#[test]
fn edge_points_match_cdshealpix_path() {
    let moc = Moc::new();
    for order in [0, 4, 8, 12] {
        for npix in sample(order) {
            let points = moc.cell_boundary(order, npix, 4).unwrap();
            assert_eq!(points.len(), 16);
            let oracle = nested::path_along_cell_edge(order as u8, npix as u64, &Cardinal::S, false, 4);
            assert_eq!(oracle.len(), 16);
            for p in &points {
                let d = nearest(*p, &oracle);
                assert!(d <= tolerance(order), "{order}/{npix}: point {p:?} is {d} from the path");
            }
        }
    }
}

#[test]
fn corners_are_the_first_point_of_each_edge() {
    let moc = Moc::new();
    let corners = moc.cell_boundary(5, 1234, 1).unwrap();
    let fine = moc.cell_boundary(5, 1234, 3).unwrap();
    assert_eq!(fine.len(), 12);
    for k in 0..4 { assert_eq!(fine[3 * k], corners[k]); }
}

#[test]
fn a_one_cell_moc_mesh_is_the_four_corners() {
    for (order, npix) in [(0, 0), (3, 500), (8, 700_000)] {
        let mut moc = Moc::new();
        moc.add_cell(CmpOperator::Or, order, npix).unwrap();
        let mesh = moc.region_mesh().unwrap();
        assert_eq!(mesh.npoint(), 4, "{order}/{npix}");
        let corners = moc.cell_boundary(order, npix, 1).unwrap();
        for c in &corners {
            let hit = (0..4).any(|i| { let p = mesh.point(i); (p[0] - c[0]).abs() < 1e-12 && (p[1] - c[1]).abs() < 1e-12 });
            assert!(hit, "{order}/{npix}: {c:?} is not a mesh point");
        }
    }
}

#[test]
fn cell_boundary_rejects_bad_arguments() {
    let moc = Moc::new();
    for (order, npix, n) in [(-1, 0, 1), (MOC_MAX_ORDER + 1, 0, 1), (2, -1, 1), (2, 192, 1), (2, 0, 0)] {
        let err = moc.cell_boundary(order, npix, n).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Invar, "{order}/{npix}/{n}: {err}");
    }
    assert!(moc.cell_boundary(2, 191, 1).is_ok());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p starlink-ast --test regions test_moc_cell_boundary::`
Expected: compile error, no method `cell_boundary`.

- [ ] **Step 3: Implement `cell_boundary` in `moc.rs`**

Validate the three arguments in that order with `Invar` errors in the `add_cell` message style (`"cell_boundary(Moc): Invalid value ({order}) supplied for parameter 'order' - must be in the range 0 to {MOC_MAX_ORDER}."`, and likewise for `npix` with `max_npix(order)` and for `points_per_edge`, "must be at least 1").
Then `nested_to_xy(npix, order)`, a `PointSet::zeros(4 * n, 2)` filled with the four corners and the interpolated edge points in grid coordinates, `self.cached_mapping(order)?.transform(&grid, false)?`, and for each result `reduce_turns` and the two `while` loops `make_corners` uses to bring RA into `[0, 2π)`, with an `Inter` error on a bad coordinate.
Document the method as the spec's library section describes it, with a `# Errors` list, and a `//` comment that it mirrors `make_corners`' corner construction.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p starlink-ast --test regions test_moc_cell_boundary::`
Expected: 5 passed.
If `a_one_cell_moc_mesh_is_the_four_corners` fails on the point count, report the count the mesh gives in the task report rather than loosening the test; the reviewer decides.

- [ ] **Step 5: CHANGELOG and spec amendment**

`CHANGELOG.md`, under `## [Unreleased]` / `### Added`, one bullet: `` - `starlink-ast`: `Moc::cell_boundary`, the ICRS positions of the corners of a HEALPix cell and of points along its edges, from the grid geometry the Moc's boundary mesh uses, so a Moc can be drawn cell by cell. ``
In the spec's "The library: a cell's boundary" tests list, replace the first bullet's "to within 1e-9 radian" with "to within 1e-4 / 2^order radian of angular separation, the corners sitting a hundred-thousandth of a cell inside the true corners as the mesh's do", and the third bullet (collinearity in grid coordinates) with "With `points_per_edge` 4, every point matches a point of `cdshealpix::nested::path_along_cell_edge` for the same cell and 4 segments per side to the same tolerance."

- [ ] **Step 6: Gates and commit**

Run `cargo fmt --all`, the clippy command, `cargo test -p starlink-ast --test regions test_moc`.
Commit `crates/starlink-ast/src/regions/moc.rs`, `crates/starlink-ast/tests/test_moc_cell_boundary.rs`, `crates/starlink-ast/tests/regions/main.rs`, `CHANGELOG.md`, the spec: `Add Moc::cell_boundary, the sky boundary of a HEALPix cell`.

---

### Task 2: The STC-S case group

**Files:**
- Create: `crates/ast-plot-demo/src/cases_stcs.rs`
- Modify: `crates/ast-plot-demo/src/lib.rs` (`pub mod cases_stcs;`)

**Interfaces:**
- Consumes: `starlink_ast::{StcsChan, Channel, AnyObject}`, `StcsChan::from_string`, `set_stcs_area(true)`, `config_mut().set_report_level(3)`, `warning_texts()`, `AnyObject::as_region`, `AnyObject::class_name`, `Region::get_region_frame`, `Frame::naxes`, `Frame::primary_frame(axis)` (0-based; returns the leaf Frame and its axis), `SkyFrame::system()`, `SkySystem::Unknown`, `starlink_ast::regions::{pick_axes_region, PickedAxes}` (0-based axes).
- Produces:

```rust
/// A corpus document that reads to a Region on the sky.
pub struct StcsCase {
    pub name: &'static str,          // the corpus name, e.g. "polygon"
    pub text: &'static str,          // the document
    pub moc_order: Option<i32>,      // the row's moc=<order>, None for moc=-
    pub cds_moc: Option<&'static str>, // the `.moc` text when moc_order is Some
}
/// What a document reads to: its sky Region and the reader's warnings.
pub struct SkyDocument {
    pub class: &'static str,   // the class of the object read, e.g. "Prism"
    pub region: DynRegion,     // the Region on the sky axes, 2-D, picked out of a compound
    pub warnings: Vec<String>,
}
pub fn read_sky_document(text: &str) -> AstResult<Option<SkyDocument>>;
pub fn stcs_cases() -> Vec<StcsCase>;
pub fn stcs_case(name: &str) -> Option<StcsCase>;
```

`read_sky_document` returns `Ok(None)` when the document reads to nothing, to something that is not a Region, to a Region with no sky axes, or to one whose sky axes belong to a SkyFrame with `SkySystem::Unknown` (GEO_C), and `Err` when the reader fails. Sky axes are found by `primary_frame` on each axis and a downcast to `SkyFrame`; the sky Region is `pick_axes_region(region, &sky_axes)` when it gives `PickedAxes::Region`, and `Ok(None)` when it gives a Frame.
`stcs_cases` walks `corpus.txt` in order (a row is `<name> moc=<order>|moc=- stcs=yes|no [indent]`, `#` starts a comment) and keeps the rows whose document gives `Ok(Some(_))`.

The corpus is compiled in as `cases.rs` compiles its headers: `const CORPUS: &str = include_str!("../../starlink-ast/tests/fixtures/stcs/corpus.txt");`, `const DOCUMENTS: [(&str, &str); 54]` of every `<name>.stcs` and `const MOCS: [(&str, &str); 20]` of every `<name>.moc` (generate the entries with a shell loop over the fixture directory and paste them).

- [ ] **Step 1: Write the failing tests**

In `cases_stcs.rs`'s `tests` module:

```rust
#[test]
fn every_corpus_document_is_built_in() {
    let rows: Vec<&str> = CORPUS.lines().filter_map(|l| l.split('#').next()?.split_whitespace().next()).collect();
    assert_eq!(rows.len(), 54);
    for name in &rows { assert!(DOCUMENTS.iter().any(|(n, _)| n == name), "{name}.stcs is not built in"); }
    for (name, _) in DOCUMENTS { assert!(rows.contains(&name), "{name} is built in but not a corpus row"); }
    let with_moc: Vec<&str> = CORPUS.lines().filter(|l| l.split('#').next().unwrap_or("").contains("moc=8")).filter_map(|l| l.split_whitespace().next()).collect();
    assert_eq!(with_moc.len(), 20);
    for name in &with_moc { assert!(MOCS.iter().any(|(n, _)| n == name), "{name}.moc is not built in"); }
}

const LISTED: [&str; 25] = [
    "misspelt-keyword", "stcs-ex1", "compound-with-time", "compound-union", "two-axis-box",
    "position-interval", "position-interval-fillfactor", "allsky", "allsky-fillfactor", "union-allsky",
    "circle-arcsec", "timeinterval-allsky", "adass2010-figure1", "adass2010-figure1-nobox", "ellipse",
    "polygon", "position", "not", "nested-intersection-difference", "velocity-interval",
    "circle-error-range", "circle-position-error", "teb-timescale", "intersection-not", "difference",
];

#[test]
fn the_group_lists_the_sky_documents_in_corpus_order() {
    let names: Vec<&str> = stcs_cases().iter().map(|c| c.name).collect();
    assert_eq!(names, LISTED);
    let with_moc = stcs_cases().iter().filter(|c| c.moc_order == Some(8) && c.cds_moc.is_some()).count();
    assert_eq!(with_moc, 20);
}

#[test]
fn geo_c_is_the_one_sky_axis_document_left_out() {
    let text = DOCUMENTS.iter().find(|(n, _)| *n == "geo-c").unwrap().1;
    // It reads to a Circle on a SkyFrame, so it is left out by its Unknown system, not by a failure.
    let mut chan = StcsChan::from_string(text);
    chan.set_stcs_area(true);
    assert_eq!(chan.read().unwrap().unwrap().class_name(), "Circle");
    assert!(read_sky_document(text).unwrap().is_none());
}

#[test]
fn a_document_without_a_space_sub_phrase_is_not_listed() {
    let text = DOCUMENTS.iter().find(|(n, _)| *n == "time-spectral").unwrap().1;
    assert!(read_sky_document(text).unwrap().is_none());
}

#[test]
fn a_compound_document_yields_its_sky_region() {
    let doc = read_sky_document(stcs_case("compound-with-time").unwrap().text).unwrap().unwrap();
    assert_eq!(doc.class, "Prism");
    assert_eq!(doc.region.naxes(), 2);
    let doc = read_sky_document(stcs_case("misspelt-keyword").unwrap().text).unwrap().unwrap();
    assert_eq!(doc.warnings.len(), 4);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo cases_stcs::`
Expected: compile error, unresolved module.

- [ ] **Step 3: Implement `cases_stcs.rs`**

The tables, the two structs, `read_sky_document`, `stcs_cases`, `stcs_case` (a lookup in `stcs_cases()` by name), each documented; a `//!` header saying the group is the corpus and why no document is typed in by hand (spec, Anti-goals).

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo cases_stcs::`
Expected: 5 passed.

- [ ] **Step 5: Gates and commit**

Run `cargo fmt --all`, clippy, `cargo test -p ast-plot-demo`.
Commit `crates/ast-plot-demo/src/cases_stcs.rs`, `crates/ast-plot-demo/src/lib.rs`: `Add the STC-S corpus as a case group of ast-plot-demo`.

---

### Task 3: The sky plot: extent, projection, header, outline and markers

**Files:**
- Create: `crates/ast-plot-demo/src/sky_plot.rs`
- Modify: `crates/ast-plot-demo/src/cases.rs` (`build_plot` split), `src/lib.rs` (`pub mod sky_plot;`)
- Modify: `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md` (one sentence)

**Interfaces:**
- Consumes: `SkyDocument` (Task 2); `Region::get_region_bounds() -> AstResult<(Vec<f64>, Vec<f64>)>` in radians; `Region::region_points() -> AstResult<PointSet>`; `starlink_ast::regions::PointList` for the downcast (`region.as_any().downcast_ref::<PointList>()`); `Plot::draw_region_outline(&mut self, grf, region)`; `Draw::draw_mark(&mut self, grf, &PointSet, marker: i32)`; `FrameSearch::convert_to(&mut self, to: &mut dyn Frame, domains: &[&str]) -> AstResult<Option<FrameSet>>` (a blanket trait on every Frame), `Frame::snapshot() -> DynFrame`, `FrameSet::frame(FrameRef::Current) -> AstResult<&dyn Frame>`, `Mapping::transform(&PointSet, forward: bool)`.
- Produces, in `cases.rs`: `pub fn plot_from_header(header: &str, head: &str, fattr: &str, gbox: [f32; 4], pbox: [f64; 4], title: &str) -> AstResult<Plot>`, the body of today's `build_plot` from the FitsChan to `set_title`, which `build_plot` then calls with `plot_box(case)` and `"A FITS test"` before `apply_settings`.
- Produces, in `sky_plot.rs`:

```rust
/// The image is IMAGE_SIZE by IMAGE_SIZE pixels, CRPIX at its center.
pub const IMAGE_SIZE: i32 = 1000;
/// The plot box of every sky plot: the image's pixel grid.
pub const SKY_PLOT_BOX: [f64; 4] = [0.5, 0.5, 1000.5, 1000.5];
/// An extent below this, in degrees, is drawn at this (circle-arcsec, position).
pub const MIN_EXTENT_DEG: f64 = 0.1;
/// The region's center in radians and its extent in degrees.
pub struct SkyExtent { pub center: [f64; 2], pub extent_deg: f64 }
pub fn sky_extent(region: &dyn Region) -> AstResult<Option<SkyExtent>>;
pub fn projection_for(extent_deg: Option<f64>) -> &'static str;   // "TAN", "ZEA" or "AIT"
pub fn sky_header(extent: Option<&SkyExtent>) -> String;
pub fn build_sky_plot(doc: &SkyDocument, name: &str, attr: &str, gbox: [f32; 4]) -> AstResult<Plot>;
pub fn draw_document(plot: &mut Plot, grf: &mut dyn Grf, doc: &SkyDocument) -> AstResult<()>;
/// The marker type a PointList's points are drawn with (PGPLOT's cross).
pub const MARKER: i32 = 2;
```

`sky_extent`: `None` when any bound is not finite or the upper Dec bound is below the lower (a negated NullRegion returns inverted bounds; the Interval with unbounded sky axes returns infinities); otherwise, with the upper RA bound raised by 2π when it is below the lower one (a region across RA 0), the center is the midpoint of each axis with RA brought into `[0, 2π)`, and the extent in degrees is the larger of the RA span times the cosine of the center Dec and the Dec span.
`projection_for`: `None` gives `"AIT"`; under 30 degrees `"TAN"`; under 150 `"ZEA"`; else `"AIT"`.
`sky_header`: the cards, one per line, `NAXIS1`, `NAXIS2` (1000), `CTYPE1 = 'RA---<proj>'`, `CTYPE2 = 'DEC--<proj>'`, `CRPIX1`, `CRPIX2` (500.5), `CRVAL1`, `CRVAL2` (the center in degrees, 0 and 0 for `None`), `CDELT1 = -s`, `CDELT2 = s`, `RADESYS = 'ICRS'`, where `s = max(extent, MIN_EXTENT_DEG) / 0.8 / 1000` degrees per pixel for TAN and ZEA and `0.36` for AIT (the whole sky across the 1000 pixels). The keyword is padded to 8 characters and followed by `= `, as the fixture headers are written, e.g. `CTYPE1  = 'RA---TAN'`; numbers are written with Rust's `{}` Display (`0`, `0.36`, `500.5`).
`build_sky_plot`: `sky_extent(&doc.region)?`, `sky_header`, `plot_from_header(&header, name, "", gbox, SKY_PLOT_BOX, name)`, then `apply_settings(&mut plot, attr)?`.
`draw_document`: a `PointList` region is drawn with `draw_mark(grf, &positions, MARKER)`, `positions` being `region_points()` converted into the Plot's current Frame through `convert_to` from the region's frame (`get_region_frame()`) to a `snapshot()` of `plot.frameset().frame(FrameRef::Current)?`, with `ErrorCode::Nocnv` when no conversion exists; any other region with `draw_region_outline(grf, region.as_ref())`.

- [ ] **Step 1: Write the failing tests**

In `sky_plot.rs`'s `tests` module, with `use starlink_ast::grf::LogGrf;` and a helper `fn doc(name: &str) -> SkyDocument` through `stcs_case` and `read_sky_document`, and `fn log(f: impl FnOnce(&mut LogGrf<Vec<u8>>)) -> String` that runs `f` and returns the log text:

```rust
#[test]
fn projection_follows_the_extent() {
    assert_eq!(projection_for(Some(5.0)), "TAN");
    assert_eq!(projection_for(Some(60.0)), "ZEA");
    assert_eq!(projection_for(Some(200.0)), "AIT");
    assert_eq!(projection_for(None), "AIT");
}

#[test]
fn the_extent_of_the_corpus_regions() {
    let e = sky_extent(doc("ellipse").region.as_ref()).unwrap().unwrap();
    assert!((e.center[0].to_degrees() - 10.0).abs() < 0.01 && (e.center[1].to_degrees() - 20.0).abs() < 0.01, "{:?}", e.center);
    assert!((7.0..7.5).contains(&e.extent_deg), "{}", e.extent_deg);
    let e = sky_extent(doc("compound-with-time").region.as_ref()).unwrap().unwrap();
    assert!((100.0..110.0).contains(&e.extent_deg), "{}", e.extent_deg);
    assert!(sky_extent(doc("allsky").region.as_ref()).unwrap().is_none());
    assert!(sky_extent(doc("timeinterval-allsky").region.as_ref()).unwrap().is_none());
}

#[test]
fn a_region_across_ra_zero_is_centered_on_itself() {
    // A Circle of radius 3 degrees at RA 1, Dec 0.
    let circle = CircleBuilder::new(SkyFrame::new(SkySystem::Icrs), vec![1.0_f64.to_radians(), 0.0])
        .unwrap()
        .radius(3.0_f64.to_radians())
        .build()
        .unwrap();
    let e = sky_extent(&circle).unwrap().unwrap();
    let ra = e.center[0].to_degrees();
    assert!(ra < 1.5 || ra > 359.5, "{ra}");
    assert!((5.5..6.5).contains(&e.extent_deg), "{}", e.extent_deg);
}

#[test]
fn a_tiny_region_gets_the_minimum_extent() {
    for name in ["circle-arcsec", "position"] {
        let e = sky_extent(doc(name).region.as_ref()).unwrap().unwrap();
        assert!(e.extent_deg < MIN_EXTENT_DEG, "{name}: {}", e.extent_deg);
        let header = sky_header(Some(&e));
        let cdelt: f64 = header.lines().find(|l| l.starts_with("CDELT2")).unwrap()[10..].trim().parse().unwrap();
        assert!((cdelt - MIN_EXTENT_DEG / 0.8 / 1000.0).abs() < 1e-12, "{name}: {header}");
        assert!(header.contains("'RA---TAN'"));
    }
}

#[test]
fn the_header_is_ait_for_the_whole_sky() {
    let header = sky_header(None);
    assert!(header.contains("'RA---AIT'") && header.contains("CRVAL1  = 0") && header.contains("CDELT2  = 0.36"), "{header}");
}

#[test]
fn every_sky_document_draws_its_grid_and_outline_or_markers() {
    for case in stcs_cases() {
        let d = read_sky_document(case.text).unwrap().unwrap();
        let gbox = graphics_box(800.0, 600.0, SKY_PLOT_BOX);
        let mut plot = build_sky_plot(&d, case.name, "", gbox).unwrap();
        let mut grf = LogGrf::new(Vec::new());
        plot.draw_grid(&mut grf).unwrap();
        let grid_lines = String::from_utf8(grf.finish().unwrap()).unwrap().matches("GLine").count();
        assert!(grid_lines > 0, "{}: no grid", case.name);
        let mut grf = LogGrf::new(Vec::new());
        draw_document(&mut plot, &mut grf, &d).unwrap();
        let text = String::from_utf8(grf.finish().unwrap()).unwrap();
        if case.name == "position" {
            assert_eq!(text.matches("GMark").count(), 1, "{}", case.name);
            assert!(!text.contains("GLine"), "{}", case.name);
        } else {
            assert!(text.contains("GLine"), "{}: no outline drawn", case.name);
        }
    }
}
```

Every one of the 25 documents builds its Plot and draws its grid and its outline or markers without error; `position` draws exactly one marker and no line; every other document draws at least one line.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo sky_plot::`
Expected: compile error, unresolved module.

- [ ] **Step 3: Split `plot_from_header` out of `build_plot` in `cases.rs`**

Run: `cargo test -p ast-plot-demo cases::`
Expected: the existing 3 tests pass unchanged.

- [ ] **Step 4: Implement `sky_plot.rs`**

The constants, `SkyExtent`, the five functions, documented; the header text built with `format!` into the card layout above.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo sky_plot::`
Expected: 6 passed.

- [ ] **Step 6: Spec amendment**

In the spec's "The demo: the picture", replace "with the point's position taken from the Region's own points (`region_points`) in its frame, which `draw_mark` converts to the Plot's current Frame" with "with the point's position taken from the Region's own points (`region_points`) and converted into the Plot's current Frame through `convert_to`, since `draw_mark` takes positions in that Frame".

- [ ] **Step 7: Gates and commit**

Run `cargo fmt --all`, clippy, `cargo test -p ast-plot-demo`.
Commit `crates/ast-plot-demo/src/sky_plot.rs`, `src/cases.rs`, `src/lib.rs`, the spec: `Draw each STC-S document's sky region on a synthesized ICRS grid`.

---

### Task 4: The MOC layers

**Files:**
- Create: `crates/ast-plot-demo/src/moc_layer.rs`
- Modify: `crates/ast-plot-demo/src/lib.rs` (`pub mod moc_layer;`)
- Modify: `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md` (one clause)

**Interfaces:**
- Consumes: `Moc::new`, `set_max_order`, `set_min_order`, `add_region(CmpOperator, &dyn Region)`, `moc_length`, `get_cell(i32) -> (i32, i64)`, `cell_boundary` (Task 1), `get_moc_string(json: bool)`, `Moc: Clone + Region`; `MocChan::from_string` and `Channel::read`; `Plot::frameset()` (`transform(&pts, false)` maps the current Frame to graphics coordinates), `Plot::graphics_box()`, `Draw::draw_poly_curve(grf, &PointSet)`; `Region::is_bounded`; `SkyDocument`, `read_sky_document`, `stcs_case`, `stcs_cases` (Task 2), `build_sky_plot`, `SKY_PLOT_BOX` (Task 3); `epaint::Mesh` (`colored_vertex`, `add_triangle`), `Shape::mesh`, `Shape::closed_line`.
- Produces:

```rust
pub struct MocBuild { pub moc: Moc, pub elapsed: std::time::Duration }
/// A Moc of `region` at `order`; with `min_equals_max` MinOrder is set to the same order.
pub fn build_moc(region: &dyn Region, order: i32, min_equals_max: bool) -> AstResult<MocBuild>;
/// 2^(slider - cell), at least 1 and at most 16.
pub fn subdivision(slider_order: i32, cell_order: i32) -> usize;
pub struct CellPolygon {
    pub order: i32,
    pub npix: i64,
    pub sky: Vec<[f64; 2]>,                 // cell_boundary(order, npix, subdivision)
    pub graphics: Option<Vec<[f32; 2]>>,    // graphics coordinates; None when the fill is skipped
}
pub fn cell_polygons(plot: &Plot, moc: &Moc, slider_order: i32) -> AstResult<Vec<CellPolygon>>;
/// The outline of every cell whose fill is skipped, through the Plot.
pub fn draw_skipped_outlines(plot: &mut Plot, grf: &mut dyn Grf, cells: &[CellPolygon]) -> AstResult<()>;
/// One filled Mesh and one closed outline per filled cell.
pub fn cell_shapes(cells: &[CellPolygon], to_screen: &dyn Fn(f32, f32) -> Pos2, fill: Color32, stroke: Stroke) -> Vec<Shape>;
pub fn read_cds_moc(text: &str) -> AstResult<Moc>;
/// (the cells only in `ast`, the cells only in `cds`)
pub fn differences(ast: &Moc, cds: &Moc) -> AstResult<(Moc, Moc)>;
/// Why a Moc has no cells, when it has none.
pub fn empty_reason(region: &dyn Region, moc: &Moc) -> AstResult<Option<&'static str>>;
/// The string MOC of the named corpus document at `order`, for the command line.
pub fn moc_text(document: &str, order: i32) -> Result<String, String>;
```

`cell_polygons`: for each cell, `cell_boundary(order, npix, subdivision(slider_order, order))`, a `PointSet` of those points transformed with `plot.frameset().transform(&pts, false)`; `graphics` is `None` when any coordinate equals `BAD_VALUE`, lies outside `plot.graphics_box()`, or the polygon's width exceeds half the graphics box's width or its height half the box's height; otherwise the points as `f32`.
`draw_skipped_outlines`: for each cell with `graphics == None`, `draw_poly_curve` over its `sky` points with the first point appended to close it.
`cell_shapes`: for each filled cell, an `epaint::Mesh` of a triangle fan about the mean of its screen points (one `colored_vertex` per point plus the center, one triangle per edge) as `Shape::mesh`, then `Shape::closed_line(points, stroke)`; a Mesh is used rather than a filled path because a subdivided cell is not convex and epaint fills only convex paths.
`read_cds_moc`: `MocChan::from_string(text)`, `read()`, `as_region()` and a downcast to `Moc`, cloned; `ErrorCode::Badin` "the MOC text holds no Moc" otherwise.
`differences`: `xor = ast.clone()` with `add_region(Xor, cds)`; `ast_only = xor.clone()` with `add_region(And, ast)`; `cds_only = xor.clone()` with `add_region(And, cds)`.
`empty_reason`: `None` unless `moc_length()? == 0`; then for a `PointList` `"0 cells: the point contains no cell center"`; for a Region that is not bounded `"0 cells: the C library's Moc of a Region covering the whole sky is empty (Starlink/ast issue 116)"`; otherwise `"0 cells: no cell center lies inside the region at this order"`.
`moc_text`: `stcs_case(document)` or `Err` naming the document and listing the names; `read_sky_document`; `build_moc(region, order, true)`; `get_moc_string(false)`; every `AstError` as `Err(e.message().to_owned())`.

- [ ] **Step 1: Write the failing tests**

In `moc_layer.rs`'s `tests` module, with helpers `doc(name)` and `plot_of(doc, name) -> Plot` (through `build_sky_plot` with `graphics_box(800.0, 600.0, SKY_PLOT_BOX)`):

```rust
#[test]
fn subdivision_is_a_power_of_two_capped_at_16() {
    assert_eq!(subdivision(8, 8), 1);
    assert_eq!(subdivision(8, 6), 4);
    assert_eq!(subdivision(8, 0), 16);
    assert_eq!(subdivision(3, 5), 1);
}

#[test]
fn every_moc_document_has_a_polygon_per_cell_at_order_8() {
    for case in stcs_cases().into_iter().filter(|c| c.moc_order == Some(8)) {
        let d = read_sky_document(case.text).unwrap().unwrap();
        let plot = plot_of(&d, case.name);
        let built = build_moc(d.region.as_ref(), 8, true).unwrap();
        let cells = cell_polygons(&plot, &built.moc, 8).unwrap();
        assert_eq!(cells.len(), built.moc.moc_length().unwrap(), "{}", case.name);
        if case.name == "polygon" { assert_eq!(cells.len(), 154); }
        if case.name == "adass2010-figure1-nobox" { assert_eq!(cells.len(), 1525); }
    }
}

#[test]
fn every_sky_document_has_a_moc_at_order_8() {
    // The spec's list of documents whose Moc the library refuses is empty today;
    // a document joining it is a change to report, so every one must build.
    for case in stcs_cases() {
        let d = read_sky_document(case.text).unwrap().unwrap();
        build_moc(d.region.as_ref(), 8, true).unwrap_or_else(|e| panic!("{}: {e}", case.name));
    }
}

#[test]
fn the_all_sky_cds_layer_is_twelve_cells_outlined_and_partly_filled() {
    let case = stcs_case("allsky").unwrap();
    let d = read_sky_document(case.text).unwrap().unwrap();
    let mut plot = plot_of(&d, "allsky");
    let cds = read_cds_moc(case.cds_moc.unwrap()).unwrap();
    assert_eq!(cds.moc_length().unwrap(), 12);
    let cells = cell_polygons(&plot, &cds, 8).unwrap();
    assert_eq!(cells.len(), 12);
    assert!(cells.iter().all(|c| c.order == 0 && c.sky.len() == 64));
    let skipped = cells.iter().filter(|c| c.graphics.is_none()).count();
    assert!(skipped > 0 && skipped < 12, "{skipped} skipped");
    let text = /* LogGrf log of draw_skipped_outlines(&mut plot, grf, &cells) */;
    assert!(text.contains("GLine"));
}

#[test]
fn cells_behind_a_tan_projection_are_skipped() {
    // The twelve order-0 cells on the TAN plot of a small region: no panic, and
    // every cell that transforms badly or lies off the plot is skipped.
    let d = doc("ellipse");
    let plot = plot_of(&d, "ellipse");
    let cds = read_cds_moc(stcs_case("allsky").unwrap().cds_moc.unwrap()).unwrap();
    let cells = cell_polygons(&plot, &cds, 8).unwrap();
    assert_eq!(cells.len(), 12);
    assert!(cells.iter().all(|c| c.graphics.is_none()));
}

#[test]
fn the_position_moc_is_empty_for_a_stated_reason() {
    let d = doc("position");
    let built = build_moc(d.region.as_ref(), 8, true).unwrap();
    assert_eq!(built.moc.moc_length().unwrap(), 0);
    assert_eq!(empty_reason(d.region.as_ref(), &built.moc).unwrap(), Some("0 cells: the point contains no cell center"));
    let d = doc("allsky");
    let built = build_moc(d.region.as_ref(), 8, true).unwrap();
    assert!(empty_reason(d.region.as_ref(), &built.moc).unwrap().unwrap().contains("issue 116"));
    let d = doc("polygon");
    let built = build_moc(d.region.as_ref(), 8, true).unwrap();
    assert_eq!(empty_reason(d.region.as_ref(), &built.moc).unwrap(), None);
}

#[test]
fn differences_are_split_by_side() {
    let case = stcs_case("adass2010-figure1-nobox").unwrap();
    let d = read_sky_document(case.text).unwrap().unwrap();
    let ast = build_moc(d.region.as_ref(), 8, true).unwrap().moc;
    let cds = read_cds_moc(case.cds_moc.unwrap()).unwrap();
    let (ast_only, cds_only) = differences(&ast, &cds).unwrap();
    assert!(ast_only.moc_length().unwrap() + cds_only.moc_length().unwrap() > 0);
    let mut check = ast_only.clone(); check.add_region(CmpOperator::And, &cds).unwrap();
    assert_eq!(check.moc_length().unwrap(), 0);
    let mut check = cds_only.clone(); check.add_region(CmpOperator::And, &ast).unwrap();
    assert_eq!(check.moc_length().unwrap(), 0);
}

#[test]
fn cell_shapes_give_a_mesh_and_an_outline_per_filled_cell() {
    let d = doc("polygon");
    let plot = plot_of(&d, "polygon");
    let moc = build_moc(d.region.as_ref(), 6, true).unwrap().moc;
    let cells = cell_polygons(&plot, &moc, 6).unwrap();
    let filled = cells.iter().filter(|c| c.graphics.is_some()).count();
    assert!(filled > 0);
    let shapes = cell_shapes(&cells, &|x, y| Pos2::new(x, 600.0 - y), Color32::RED, Stroke::new(1.0, Color32::WHITE));
    assert_eq!(shapes.iter().filter(|s| matches!(s, Shape::Mesh(_))).count(), filled);
    assert_eq!(shapes.iter().filter(|s| matches!(s, Shape::Path(_))).count(), filled);
}

#[test]
fn moc_text_is_the_string_moc() {
    let d = doc("polygon");
    let moc = build_moc(d.region.as_ref(), 8, true).unwrap().moc;
    assert_eq!(moc_text("polygon", 8).unwrap(), moc.get_moc_string(false).unwrap());
    let err = moc_text("nosuch", 8).unwrap_err();
    assert!(err.contains("nosuch") && err.contains("polygon"), "{err}");
    assert!(moc_text("polygon", 99).is_err());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo moc_layer::`
Expected: compile error, unresolved module.

- [ ] **Step 3: Implement `moc_layer.rs`**

The items above, documented; the `//!` header saying the cells are AST's own and why the CDS layer is drawn through the same code (spec, Anti-goals).

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo moc_layer::`
Expected: 9 passed.
If `the_all_sky_cds_layer_is_twelve_cells_outlined_and_partly_filled` finds every cell skipped or none, report the counts in the task report rather than changing the assertion.

- [ ] **Step 5: Spec amendment**

In the spec's "Tests, all headless", replace "for `allsky` the CDS layer has twelve cells, all outlined through `draw_poly_curve` and none filled under AIT" with "for `allsky` the CDS layer has twelve cells, each with its boundary, some filled and the seam-straddling ones outlined through `draw_poly_curve` instead".

- [ ] **Step 6: Gates and commit**

Run `cargo fmt --all`, clippy, `cargo test -p ast-plot-demo`.
Commit `crates/ast-plot-demo/src/moc_layer.rs`, `src/lib.rs`, the spec: `Build and rasterize the AST and CDS MOC layers of an STC-S document`.

---

### Task 5: The window: group, controls, side panel, status line

**Files:**
- Modify: `crates/ast-plot-demo/src/grf.rs` (`to_screen` public), `src/app.rs`, `src/cases_stcs.rs` (`DOCUMENTS` made `pub(crate)`)
- Modify: `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md` (one clause)

**Interfaces:**
- Consumes: Tasks 2 to 4; `EguiGrf::new`, `into_shapes`; `egui::Context::copy_text(String)`; `egui::Slider::new(&mut i32, 3..=12).integer()`, `Response::dragged()`; `TopBottomPanel::bottom`, `SidePanel::right`.
- Produces, in `grf.rs`: `pub fn to_screen(&self, x: f32, y: f32) -> Pos2` (today's private method, with a doc comment).
- Produces, in `app.rs`:

```rust
/// What the MOC controls ask for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MocSettings { pub on: bool, pub order: i32, pub min_equals_max: bool, pub cds: bool }
/// Whether the CDS overlay can be drawn: the case has a `.moc` and the order is its order.
pub fn cds_available(case: &StcsCase, order: i32) -> bool;
/// Mocs built so far, by (case index, order, MinOrder flag), with a count of builds for the tests.
pub struct MocCache { /* HashMap<(usize, i32, bool), Rc<MocBuild>>, builds: usize */ }
impl MocCache {
    pub fn get_or_build(&mut self, key: (usize, i32, bool), region: &dyn Region) -> AstResult<Rc<MocBuild>>;
    /// How many Mocs have been built.
    pub fn builds(&self) -> usize;
}
/// The status line's text.
pub fn status_text(order: i32, cells: usize, filled: usize, skipped: usize, ast_only: Option<usize>, cds_only: Option<usize>, elapsed: Duration, reason: Option<&str>) -> String;
pub struct StcsDrawing { pub shapes: Vec<Shape>, pub status: String, pub errors: Vec<String> }
pub fn draw_stcs_case(ctx: &egui::Context, rect: Rect, case: &StcsCase, doc: &SkyDocument, attr: &str, settings: MocSettings, cache: &mut MocCache, case_index: usize, foreground: Color32, background: Color32) -> Result<StcsDrawing, String>;
```

`draw_stcs_case`: `graphics_box(rect, SKY_PLOT_BOX)`, `EguiGrf::new`, `build_sky_plot`, `draw_grid` (an error here is the `Err`); then each layer separately, an error going into `errors` as `"<layer>: <message>"` with the layer named `outline`, `AST MOC` or `CDS MOC`, and the picture going on: `draw_document`; with `settings.on`, the Moc from the cache, `cell_polygons`, `draw_skipped_outlines`, `cell_shapes` in the AST color (a translucent fill of PGPLOT color 3's hue, builder's choice) pushed after the Grf's shapes; with `settings.cds` and `cds_available`, `read_cds_moc`, its polygons in a second color, and `differences`, whose cells get a heavier `closed_line`. `status` from `status_text` and `empty_reason`.
`status_text` reads, for example, `Order 8: 1525 cells, 1500 filled, 25 outlined only; AST only 12, CDS only 40; add_region 0.022 s` with the `AST only ... CDS only ...` clause only when both counts are given and the `reason` appended after a `; ` when given.

The app: `stcs: Vec<StcsCase>`, `selected_stcs: Option<usize>` alongside `selected3d` (one of the three selections active), `stcs_doc: Option<(usize, Rc<SkyDocument>)>` read when the selection changes, `moc: MocSettings` (defaults `on: false, order: 8, min_equals_max: true, cds: false`), `order_edit: i32` bound to the slider and copied into `moc.order` when the slider's response is not `dragged()`, `moc_cache: MocCache`, and the drawing cached under a key extended with `MocSettings` as `DrawingKey` caches the 2-D drawing.
The Case menu gains an "STC-S" heading between "3-D" and "2-D" listing `stcs` by name (raise `COMBO_HEIGHT` if the popup no longer shows the group).
The top bar, for an STC-S selection, adds: a "MOC" checkbox, the order slider labeled "Order", a "MinOrder = MaxOrder" checkbox, a "CDS MOC" checkbox disabled with the tooltip "The corpus has no MOC for this document" or "The corpus MOC is at order N" when `cds_available` is false, and "Copy MOC" and "Copy JSON" buttons calling `ctx.copy_text` with `get_moc_string(false)` and `(true)` of the cached Moc.
A right side panel titled with the case name shows the STC-S text in a monospace read-only field and the warnings as a list; a bottom panel shows `status` and, under it, each entry of `errors` in `error_fg_color`.

- [ ] **Step 1: Write the failing tests**

In `grf.rs`'s tests: `to_screen_maps_the_origin_to_the_rects_bottom_left` (an `EguiGrf` on `Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(110.0, 220.0))` maps `(0, 0)` to `(10, 220)` and `(100, 200)` to `(110, 20)`).
In `app.rs`'s tests, beside the existing ones (reuse their `run` helper and `eframe::Frame::_new_kittest()` pattern):

```rust
#[test]
fn the_cds_layer_is_offered_only_at_its_order() {
    let polygon = stcs_case("polygon").unwrap();
    assert!(cds_available(&polygon, 8));
    assert!(!cds_available(&polygon, 10));
    assert!(!cds_available(&stcs_case("compound-union").unwrap(), 8));
}

#[test]
fn the_moc_is_built_once_per_key() {
    let d = read_sky_document(stcs_case("polygon").unwrap().text).unwrap().unwrap();
    let mut cache = MocCache::default();
    for key in [(15, 8, true), (15, 8, true), (15, 6, true), (15, 8, false)] { cache.get_or_build(key, d.region.as_ref()).unwrap(); }
    assert_eq!(cache.builds(), 3);
}

#[test]
fn the_status_line_names_every_count() {
    let s = status_text(8, 1525, 1500, 25, Some(12), Some(40), Duration::from_millis(22), None);
    assert_eq!(s, "Order 8: 1525 cells, 1500 filled, 25 outlined only; AST only 12, CDS only 40; add_region 0.022 s");
    let s = status_text(8, 0, 0, 0, None, None, Duration::from_millis(1), Some("0 cells: the point contains no cell center"));
    assert_eq!(s, "Order 8: 0 cells, 0 filled, 0 outlined only; add_region 0.001 s; 0 cells: the point contains no cell center");
}

#[test]
fn an_stcs_case_with_the_moc_on_draws_cells_and_a_status() {
    let index = stcs_cases().iter().position(|c| c.name == "polygon").unwrap();
    let mut app = DemoApp::default();
    app.select_stcs(index);                    // the method the Case menu calls
    app.moc = MocSettings { on: true, order: 8, min_equals_max: true, cds: true };
    let ctx = egui::Context::default();
    let input = RawInput { screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0))), ..Default::default() };
    let output = ctx.run(input, |ctx| eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest()));
    assert!(output.shapes.iter().any(|c| matches!(c.shape, Shape::Mesh(_))), "no cell is filled");
    let texts: Vec<String> = output.shapes.iter().filter_map(|c| match &c.shape { Shape::Text(t) => Some(t.galley.text().to_owned()), _ => None }).collect();
    assert!(texts.iter().any(|t| t.starts_with("Order 8: 154 cells")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("Polygon ICRS")), "the STC-S text is shown");
}

#[test]
fn the_position_case_shows_why_its_moc_is_empty() {
    let index = stcs_cases().iter().position(|c| c.name == "position").unwrap();
    let mut app = DemoApp::default();
    app.select_stcs(index);
    app.moc = MocSettings { on: true, order: 8, min_equals_max: true, cds: false };
    let ctx = egui::Context::default();
    let input = RawInput { screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0))), ..Default::default() };
    let output = ctx.run(input, |ctx| eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest()));
    let texts: Vec<String> = output.shapes.iter().filter_map(|c| match &c.shape { Shape::Text(t) => Some(t.galley.text().to_owned()), _ => None }).collect();
    assert!(texts.iter().any(|t| t.contains("the point contains no cell center")), "{texts:?}");
}

#[test]
fn a_refused_layer_is_reported_not_dropped() {
    // geo-c reads to a Circle on a SkyFrame with an Unknown system; made into a
    // SkyDocument by hand, its outline and Moc are refused while its grid is drawn.
    let text = crate::cases_stcs::DOCUMENTS.iter().find(|(n, _)| *n == "geo-c").unwrap().1;
    let mut chan = StcsChan::from_string(text);
    chan.set_stcs_area(true);
    let obj = chan.read().unwrap().unwrap();
    let doc = SkyDocument { class: obj.class_name(), region: obj.as_region().unwrap().clone_region(), warnings: Vec::new() };
    let case = StcsCase { name: "geo-c", text, moc_order: None, cds_moc: None };
    let settings = MocSettings { on: true, order: 8, min_equals_max: true, cds: false };
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
    let drawing = run(|ctx| draw_stcs_case(ctx, rect, &case, &doc, "", settings, &mut MocCache::default(), 0, Color32::WHITE, Color32::BLACK)).unwrap();
    assert!(!drawing.shapes.is_empty(), "the grid is drawn");
    assert_eq!(drawing.errors.len(), 2, "{:?}", drawing.errors);
    assert!(drawing.errors[0].starts_with("outline: ") && drawing.errors[1].starts_with("AST MOC: "), "{:?}", drawing.errors);
}
```

(`DOCUMENTS` is private to `cases_stcs.rs`; give it `pub(crate)` visibility for this test. `Region::clone_region` gives the owned copy.)

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo app::` and `cargo test -p ast-plot-demo grf::`
Expected: compile errors (`MocSettings`, `cds_available`, `select_stcs`, `to_screen` private).

- [ ] **Step 3: Implement the window changes**

`to_screen` public; the items above in `app.rs`; `select_stcs(&mut self, index: usize)` sets the selection, clears the other two, reads the document and resets the attributes as `reset_attributes` does (an STC-S case's own attributes are `""`).

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo`
Expected: every test passes, the earlier modules' included.

- [ ] **Step 5: Spec amendment**

In the spec's "The demo: the picture", replace "with the library's error message in the status area in that layer's color" with "with the library's error message in the status area, named for its layer".

- [ ] **Step 6: Gates and commit**

Run `cargo fmt --all`, clippy, `cargo test -p ast-plot-demo`.
Commit `crates/ast-plot-demo/src/grf.rs`, `src/app.rs`, `src/cases_stcs.rs` (the visibility change), the spec: `Show the STC-S group with its MOC controls, side panel and status line`.

---

### Task 6: The `moc` subcommand and the documentation

**Files:**
- Modify: `crates/ast-plot-demo/src/cli.rs`, `src/main.rs`, `README.md`
- Modify: `PLAN.md`, `docs/superpowers/specs/2026-12-02-stcschan-design.md`

**Interfaces:**
- Consumes: `moc_text(document, order)` (Task 4).
- Produces, in `cli.rs`: `pub fn moc_command(args: &[String]) -> Option<Result<String, String>>`, `None` unless `args[0] == "moc"`; `Some(Err(..))` with the usage when the count is not 3 or the order is not an integer; otherwise `Some(moc_text(&args[1], order))`.
  `USAGE` gains, after the existing form, the lines

  ```
         ast-plot-demo moc <document> <order>

    moc          print the string MOC of the named STC-S corpus document at
                 the HEALPix order, with MinOrder equal to MaxOrder, and exit
  ```

- `main.rs`: before `case_from_args`, `moc_command(&args)`: `Some(Ok(text))` prints it and returns; `Some(Err(message))` prints the message to standard error and exits 1.

- [ ] **Step 1: Write the failing tests**

In `cli.rs`'s tests:

```rust
#[test]
fn the_moc_subcommand_prints_the_string_moc() {
    let out = moc_command(&args(&["moc", "polygon", "8"])).unwrap().unwrap();
    assert_eq!(out, crate::moc_layer::moc_text("polygon", 8).unwrap());
    assert!(out.contains("8/"), "{out}");   // the string MOC lists orders ascending; 8 is its last
}

#[test]
fn a_bad_moc_command_shows_the_usage() {
    for a in [&["moc"][..], &["moc", "polygon"], &["moc", "polygon", "x"]] {
        let err = moc_command(&args(a)).unwrap().unwrap_err();
        assert!(err.contains(USAGE), "{a:?}: {err}");
    }
    let err = moc_command(&args(&["moc", "nosuch", "8"])).unwrap().unwrap_err();
    assert!(err.contains("nosuch"), "{err}");
}

#[test]
fn a_header_argument_is_not_the_subcommand() {
    assert!(moc_command(&args(&["my.head"])).is_none());
    assert!(moc_command(&[]).is_none());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p ast-plot-demo cli::`
Expected: compile error, `moc_command` not found.

- [ ] **Step 3: Implement `moc_command`, the usage text and the `main.rs` dispatch**

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p ast-plot-demo cli::`
Expected: 9 passed (the 6 existing and these 3).
Then run the program once: `cargo run -q -p ast-plot-demo -- moc polygon 8 | head -c 200` prints a MOC starting `8/`, and `cargo run -q -p ast-plot-demo -- moc nosuch 8; echo "exit $?"` prints the error and `exit 1`.

- [ ] **Step 5: Documentation**

`crates/ast-plot-demo/README.md`: a section "STC-S regions and MOCs" after "3-D cases" covering: the "STC-S" heading lists the corpus documents that read to a Region on the sky (25 today; `geo-c` is an Earth frame and is left out, and documents with no space sub-phrase are not sky regions); the picture (grid in TAN, ZEA or AIT by the region's extent, the outline through the Plot, a PointList as markers); the controls (MOC, Order, MinOrder = MaxOrder, CDS MOC, Copy MOC, Copy JSON) and what the colors and the heavier outlines mean; the status line; the `moc` subcommand; the Aladin workflow (Copy MOC, in Aladin `File` > `Load MOC` or paste into the command line as a MOC, load the same STC-S text as an overlay, compare; the CDS MOC is the `moc` crate's and admits every cell the region overlaps where AST admits the cells whose centers it contains, so the two differ along the boundary); the AllSky caveat (AST's Moc of a Region covering the whole sky is empty, Starlink/ast issue 116) and the point caveat (a point's Moc is empty, `docs/issues/c-library-quirks.md`); and that the by-eye check is the user's, as for the 3-D mode.
`PLAN.md` §7 table: a row after the "FITS plotter in the browser" row: `| STC-S regions and their MOCs in the egui demo (`docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md`) | DONE 2026-12-03 — the corpus's sky documents as a third case group of `ast-plot-demo`, outlines through the Plot, AST's Moc drawn cell by cell from `Moc::cell_boundary`, the corpus's CDS MOC overlaid with the differences marked, `ast-plot-demo moc <document> <order>`; the by-eye check against Aladin is the user's | — |` (with the date of the commit).
`docs/superpowers/specs/2026-12-02-stcschan-design.md`, the browser page bullet ending "exposing cell corners is the one new library piece": append the sentence `That piece exists: Moc::cell_boundary, added by the egui demo (2026-12-03-stcs-moc-demo-design.md).`

- [ ] **Step 6: Gates and commit**

Run `cargo fmt --all`, clippy, `cargo test -p ast-plot-demo`, and `cargo test -p starlink-ast --test meta` (the source-header and area-membership gates).
Commit `crates/ast-plot-demo/src/cli.rs`, `src/main.rs`, `README.md`, `PLAN.md`, `docs/superpowers/specs/2026-12-02-stcschan-design.md`: `Add the moc subcommand and document the STC-S demo`.

---

## Self-review notes

- Spec coverage: Goals 1 to 8 map to Tasks 2, 3, 4 and 5 (group, picture, MOC toggle and slider, CDS overlay with differences, copy buttons, status line), Task 6 (command line) and Task 1 (library method); Non-goals and Anti-goals are Global Constraints; every Constraint is in a task (`include_str!` Task 2, `set_max_order` once Task 4, MinOrder default Task 4 and 5, recompute on release Task 5, AllSky honesty Task 4's `empty_reason`); Documentation items are Tasks 1 and 6; the "Decisions after the builder check" are Tasks 1 (edge points), 4 (seam outlines, `position` reason) and 2 (`geo-c` out).
- Four spec corrections, each amended by the task that makes it: the oracle tolerance and the edge-point oracle (Task 1), the `draw_mark` conversion (Task 3), the all-sky fill expectation (Task 4), the layer error's color (Task 5).
- Names used across tasks: `SkyDocument`, `StcsCase`, `read_sky_document`, `stcs_cases`, `stcs_case` (Task 2) in Tasks 3 to 6; `build_sky_plot`, `draw_document`, `SKY_PLOT_BOX` (Task 3) in Tasks 4 and 5; `build_moc`, `MocBuild`, `cell_polygons`, `CellPolygon`, `draw_skipped_outlines`, `cell_shapes`, `read_cds_moc`, `differences`, `empty_reason`, `moc_text` (Task 4) in Tasks 5 and 6; `cell_boundary` (Task 1) in Task 4.

# Moc Boundary Descent Stage 2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the boundary-mesh descent that Starlink/ast 2cdc7ceb (PR 124) gave `astAddRegion` into `Moc::add_region`, so that the port's Moc at the default `MinOrder` holds exactly the cells C holds and the center rule the stage 1 oracles pin.

**Architecture:** `crates/starlink-ast/src/regions/moc.rs` gains the C statics function for function: cell keys and parents, the boundary mesh and its measurement (`MeshLength`, `MeshScale`, `BoundaryMesh`), the per-order key tables (`BoundaryKeys`, `InBoundary`), the child round trip (`UsedChildren`), and a boundary path through `put_cell` that subdivides a cell at an order below `MaxOrder` only when the boundary passes near it, testing one center point otherwise. `add_region` wires the mesh in and reports `Nocnv` with C's wording when the Region's Frame cannot reach ICRS. Pixel masks keep the nine-point search. Tests are the sixteen checks testmoc.c gained, exact equality against the C Mocs captured at the pin, and the existing CDS sweeps with their miss explanations removed.

**Tech Stack:** Rust 2024, `starlink-ast` (no new dependencies); the reference C library at `reference/starlink-ast` (pin 2cdc7ceb, built in `reference/starlink-ast/build`) for probes and timing; `tools/oracle_fixtures/time_stcs_moc.sh` for the performance record.

**Spec:** `docs/superpowers/specs/2026-12-06-moc-boundary-descent-validation-design.md` (section "Stage 2: port the algorithm"); the C design it ports is `reference/starlink-ast/docs/superpowers/specs/2026-12-05-moc-boundary-descent-design.md`, and the C source is `reference/starlink-ast/src/moc.c` at 2cdc7ceb, whose line numbers this plan cites.

## Global Constraints

- The port mirrors moc.c at 2cdc7ceb function for function and branch for branch; no tolerance, threshold or iteration count appears without a C line to cite in a `//` comment (CLAUDE.md stop signal 1). The constants are C's: `HALF 0.49999`, `MAXBOX 262144`, `BOXCHUNK 65536`, `MESHMAX 2097152`, `KEYBIAS 1<<30`, the MeshSize floor `200`.
- Where a test value in this plan disagrees with what the C source does, the C source wins; the implementer corrects the value in the same commit and records the correction in the task report.
- Every Moc comparison in a test is exact: two Mocs agree when their XOR has `MocLength` 0. No `ndiff <=` tolerance remains for `add_region`.
- The public Rust API does not change shape. The one behavior change outside `add_region`'s cells: `add_region` and `add_pixel_mask` report `ErrorCode::Nocnv` where they reported `Nodef` for a Frame that cannot be converted to ICRS, with C's message text.
- Rendered Rust docs carry no C file or line citations and no internal C names; provenance goes in `//` comments. Existing `#[doc(alias)]` attributes stay.
- Integration tests use the public API only and live in the `regions` test program; run one file with `cargo test -p starlink-ast --test regions <file>::`. Unit tests of private functions go in `moc.rs`'s `#[cfg(test)] mod tests`.
- No skip mode in a data-driven test; a case that cannot be compared goes in a named exclusion list with a reason and a companion test that fails when it starts passing.
- Fixtures under `crates/starlink-ast/tests/fixtures/` are mirrored from the C tree and are not touched by this plan.
- CDS crates (`cdshealpix`, `moc`, `stc-s`) are used only in `starlink-ast` tests; nothing is added to `ast-plot-demo/Cargo.toml`.
- Before every commit: `cargo fmt --all`, then `"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings` (plain `cargo clippy` runs a stale driver), then commit with `SKIP=cargo-clippy git commit`. Stage files by name, never `git add -A`. Never commit `docs/perf/2026-10-29-linux-x86_64-native.tsv`, `roman-linux.txt`, build directories or `.superpowers/`.
- Every commit message is an imperative sentence like the branch's existing ones and ends with the two paragraphs `Generated with AI` and `Co-Authored-By: SLAC AI`, separated by a blank line. Fixes to an earlier commit of this plan use `git commit --fixup <sha>`.
- Markdown: one sentence per line, American spelling (C identifiers keep their own spelling).
- Work on branch `u/timj/moc-boundary-descent-validation` (port PR 36) in the main checkout, no worktree. Never push. Never touch `/sdf/home/t/timj/WORK/ast`.
- C probes and the reference `ctest` need `LD_PRELOAD=build/libast_pal.so.9:build/libast_cminpack.so.9` from `reference/starlink-ast`; C builds run with the conda compiler variables unset.
- Performance target: within 10% of C at the default `MinOrder` on the `adass2010-figure1` document at orders 8, 10 and 12, Rust release against the Release C build, measured by `time_stcs_moc.sh`.
- A user-visible change gets a `CHANGELOG.md` entry under `Unreleased` in the same change.

## Review Focus

- A Region with no usable boundary mesh (a `NullRegion`, an `Interval` open on an axis, a whole-sky Region whose mesh has bad points) must still get its Moc through the nine-point search with no error. Pinned by Task 4 `check_null_region_moc` and Task 5's `the_port_matches_c_at_the_default_min_order` over the AllSky and interval rows, which C leaves empty.
- A caller's `MeshSize` below 200 must neither shrink the bounding box nor change the cells, and the caller's Region must keep its attribute. Pinned by Task 4 `check_coarse_mesh_size_box` and `check_caller_mesh_size`.
- `MinOrder` at or above `MaxOrder` on a negated Region must still coarsen through the oversample path with `MinOrder` equal to `MaxOrder` and no boundary mesh. Pinned by Task 3's gate on the unchanged `region_moc_add_oracle` capture and the existing `check_oversample_negate` test.
- A boundary longer than `MESHMAX` grid units at `MaxOrder` must widen the dilation radius rather than lose cells. Pinned by Task 2 `boundary_mesh_clamps_the_mesh_size` (MeshSize `MESHMAX`, spacing above 1) and Task 1 `boundary_keys_widens_the_radius_for_a_coarse_mesh` (`brad` above 1).
- A Region whose Frame cannot reach ICRS must fail with `Nocnv` and leave the Moc as it was, for Regions and for pixel masks. Pinned by Task 3 `check_unknown_system_error` and Task 5 `the_port_refuses_every_no_moc_row_as_c_does`.

---

### Task 1: Boundary cell keys and the per-order key tables

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (the `CellList` struct near line 2879; new private functions beside `grid_index`; `#[cfg(test)] mod tests` near line 4522)

**Interfaces:**
- Consumes: `CellList { maxorder: i32, maps: Vec<Option<DynMapping>>, ix, iy }` as it stands; `PointSet::{npoint, axis}`; `BAD_VALUE` / `is_bad`.
- Produces:
  - `const KEYBIAS: i64 = 1 << 30;` (moc.c:109)
  - `fn cell_key(ix: i64, iy: i64) -> i64` (moc.c:3488, `CellKey`): `((iy + KEYBIAS) << 32) | (ix + KEYBIAS)`.
  - `fn parent_index(g: i64) -> i64` (moc.c:7740, `ParentIndex`): `h = g + 1`; `h / 2` for `h >= 0`, else `-((-h + 1) / 2)`.
  - `CellList` gains `bkey: Vec<Vec<i64>>` (sorted, unique keys per order, index = order, length `maxorder + 1`), `brad: Vec<i32>` (dilation radius per order), `boundary: bool`.
  - `fn boundary_keys(clist: &mut CellList, mesh: &PointSet, minorder: i32, spacing: f64)` (moc.c:3234, `BoundaryKeys`): keys of the `MaxOrder` cells holding each mesh point (`floor(p + 0.5)` on each axis, points with a bad axis skipped), then for `order` from `maxorder - 1` down to `minorder` the parents of the previous order's keys through `parent_index` on each decoded index, sorted and deduplicated and stored in `bkey[order]`; `brad[order] = max(1, ceil(spacing / 2^(maxorder - order)))`; `boundary = true`. The key of order `maxorder` itself is not stored, as in C.
  - `fn in_boundary(clist: &CellList, order: i32, ix: i64, iy: i64) -> bool` (moc.c:6140, `InBoundary`): binary search of `cell_key(ix + dx, iy + dy)` over `dx, dy` in `-brad[order]..=brad[order]`; false when `bkey[order]` is empty.

- [ ] **Step 1: Write the failing unit tests in `moc.rs`'s `mod tests`**

```rust
#[test]
fn parent_index_inverts_the_child_rule() {
    // A cell (ix, iy) at one order has children 2*ix - 1 + a, a in {0, 1}, at the next.
    for ix in -4..=4_i64 {
        for a in 0..2_i64 {
            assert_eq!(parent_index(2 * ix - 1 + a), ix, "child of {ix}");
        }
    }
}

#[test]
fn cell_key_packs_both_indices_without_collision() {
    assert_ne!(cell_key(1, 2), cell_key(2, 1));
    assert_eq!(cell_key(3, -5), ((-5 + KEYBIAS) << 32) | (3 + KEYBIAS));
    assert_eq!((cell_key(3, -5) & 0xFFFF_FFFF) - KEYBIAS, 3);
    assert_eq!((cell_key(3, -5) >> 32) - KEYBIAS, -5);
}

#[test]
fn boundary_keys_records_the_ancestors_of_each_mesh_point() {
    let mut clist = empty_cell_list(3);           // a CellList at maxorder 3 with no maps needed
    // PointSet::from_rows takes points, each a slice of coordinates; both lie in cell (4, 4) at order 3.
    let mesh = PointSet::from_rows([[4.2, 4.4], [4.4, 4.3]]);
    boundary_keys(&mut clist, &mesh, 0, 0.7);
    assert!(clist.boundary);
    assert!(clist.bkey[3].is_empty());
    assert_eq!(clist.bkey[2], vec![cell_key(2, 2)]);
    assert_eq!(clist.bkey[1], vec![cell_key(1, 1)]);
    assert_eq!(clist.bkey[0], vec![cell_key(1, 1)]);
    assert_eq!(&clist.brad[0..3], &[1, 1, 1]);
}

#[test]
fn boundary_keys_widens_the_radius_for_a_coarse_mesh() {
    let mut clist = empty_cell_list(3);
    let mesh = PointSet::from_rows([[4.2, 4.4]]);
    boundary_keys(&mut clist, &mesh, 0, 3.0);
    // A spacing of 3 maxorder cells is 1.5 cells at order 2, 0.75 at order 1, 0.375 at order 0.
    assert_eq!(&clist.brad[0..3], &[1, 1, 2]);
}

#[test]
fn in_boundary_tests_the_dilated_neighborhood() {
    let mut clist = empty_cell_list(3);
    let mesh = PointSet::from_rows([[4.2, 4.4]]);
    boundary_keys(&mut clist, &mesh, 0, 0.7);
    assert!(in_boundary(&clist, 2, 2, 2));
    assert!(in_boundary(&clist, 2, 3, 3));
    assert!(in_boundary(&clist, 2, 1, 1));
    assert!(!in_boundary(&clist, 2, 4, 4));
    assert!(!in_boundary(&clist, 3, 4, 4));   // no keys are stored at maxorder
}
```

`empty_cell_list(maxorder)` is a test-only constructor the implementer adds beside the tests (empty `maps`, `ix`, `iy`, the three new fields sized `maxorder + 1`).

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p starlink-ast --lib regions::moc::tests::`
Expected: FAIL to compile (`cell_key`, `parent_index`, `boundary_keys`, `in_boundary`, `bkey` not found).

- [ ] **Step 3: Implement the constant, the two pure functions, the three `CellList` fields and `boundary_keys` / `in_boundary`**

Decode a key with `(key & 0xFFFF_FFFF) - KEYBIAS` for `ix` and `(key >> 32) - KEYBIAS` for `iy`, as C does at moc.c:3234-3360; `sort_unstable` followed by `dedup` stands in for `qsort` plus the unique pass.
Initialize the new fields wherever `CellList` is built (the one site in `fill_cells` near line 3557): `bkey: vec![Vec::new(); n]`, `brad: vec![0; n]`, `boundary: false`, with `n = maxorder as usize + 1`.
Cite the C function and line in a `//` comment above each function.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p starlink-ast --lib regions::moc::tests::`
Expected: PASS, and the existing `bounds_beyond_any_grid_index_are_an_error` still passes.

- [ ] **Step 5: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/src/regions/moc.rs
SKIP=cargo-clippy git commit -m "Add the boundary cell keys and per-order key tables to the Moc cell list"
```

(with the two trailer paragraphs appended to the message).

---

### Task 2: Measuring the boundary and choosing the mesh

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (new private functions beside those of Task 1; tests in `mod tests`)

**Interfaces:**
- Consumes: `Region::reg_mesh(&self) -> AstResult<PointSet>` (regions/mod.rs:885), `Region::set_mesh_size(&mut self, usize)` / `mesh_size()` / `clear_mesh_size()` (data.rs:354), `Region::get_region_frameset()` and `FrameSet::mapping(FrameRef::Base, FrameRef::Current)` for `astRegMapping`, `CmpRegion::region1()` / `region2()` (cmpregion.rs:403, 412), `Moc::test_max_order()` / `max_order()`, `PointList`, `Mapping::simplify`, `UnitMap`, `CmpMap::new(a, b, Composition::Series)`, `Mapping::transform(&PointSet, forward: bool)`.
- Produces:
  - `const MESHMAX: usize = 2_097_152;` (moc.c, `MESHMAX`, 2^21)
  - `fn mesh_length(mesh: &PointSet) -> Option<f64>` (moc.c:7068, `MeshLength`): the sum of the distances between consecutive points, closing the loop from the last point to the first; `None` for an empty mesh or any bad point (C returns `AST__BAD`).
  - `fn mesh_scale(region: &dyn Region, map: Option<&dyn Mapping>, maxorder: i32, length: &mut f64, spacing: &mut f64) -> AstResult<bool>` (moc.c:7139, `MeshScale`): a `CmpRegion` contributes its `astRegMapping` (simplified and composed after `map` when `map` is given, unless the simplified mapping is a `UnitMap`, in which case `map` alone is passed on) and recurses into both children; a `Moc` leaf raises `spacing` to `2^(maxorder - MaxOrder)` when its `MaxOrder` is set; a `PointList` leaf contributes nothing; any other leaf's `reg_mesh`, transformed through `map` when given, has its `mesh_length` taken, and the longest leaf length is kept in `length`. Returns `Ok(false)` when a leaf mesh cannot be measured, exactly where C returns 0.
  - `fn boundary_mesh(region: &mut dyn Region, maxorder: i32) -> Option<(PointSet, f64)>` (moc.c:3365, `BoundaryMesh`): runs `mesh_scale(region, None, maxorder, ..)`; on success sets `MeshSize` to `ceil(length)` clamped to `200..=MESHMAX`, takes `reg_mesh`, and rejects a mesh whose `mesh_length` is `None`; the spacing returned is `max(length / meshsize, mocspacing)`. Any error from the Region calls is swallowed and gives `None`, as C runs with error reporting off and clears the status (moc.c:3365-3450); say so in the `//` comment.

- [ ] **Step 1: Write the failing unit tests**

```rust
fn plane_circle(x: f64, y: f64, r: f64) -> Circle {
    CircleBuilder::new(BasicFrame::new(2), vec![x, y]).unwrap().radius(r).build().unwrap()
}

#[test]
fn mesh_length_sums_the_closed_loop() {
    let square = PointSet::from_rows([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    assert_eq!(mesh_length(&square), Some(4.0));
    let holed = PointSet::from_rows([[0.0, 0.0], [1.0, 0.0], [BAD_VALUE, 1.0]]);
    assert_eq!(mesh_length(&holed), None);
    assert_eq!(mesh_length(&PointSet::zeros(0, 2)), None);
}

#[test]
fn mesh_scale_measures_the_longest_leaf() {
    // Two circles in a plain 2-D Frame stand in for grid coordinates.
    let both = CmpRegion::new(plane_circle(0.0, 0.0, 10.0), plane_circle(100.0, 0.0, 30.0), CmpOperator::Or)
        .unwrap()
        .build()
        .unwrap();
    let (mut length, mut spacing) = (0.0, 0.0);
    assert!(mesh_scale(&both, None, 8, &mut length, &mut spacing).unwrap());
    let circumference = 2.0 * std::f64::consts::PI * 30.0;
    assert!((length - circumference).abs() < 0.01 * circumference, "{length}");
    assert_eq!(spacing, 0.0);
}

#[test]
fn mesh_scale_takes_the_cell_size_of_a_moc_leaf() {
    let mut moc = Moc::new();
    moc.set_max_order(5).unwrap();
    moc.add_cell(CmpOperator::Or, 5, 100).unwrap();
    let (mut length, mut spacing) = (0.0, 0.0);
    assert!(mesh_scale(&moc, None, 8, &mut length, &mut spacing).unwrap());
    assert_eq!(spacing, 8.0);
    assert_eq!(length, 0.0);
}

#[test]
fn mesh_scale_rejects_a_region_without_a_measurable_mesh() {
    let null = NullRegion::new(BasicFrame::new(2));
    let (mut length, mut spacing) = (0.0, 0.0);
    // C returns 0 here; whether the port reports it as Ok(false) or as the error the mesh call
    // raised is for the C control flow to decide, and either is a rejection.
    assert!(!matches!(mesh_scale(&null, None, 8, &mut length, &mut spacing), Ok(true)));
}

#[test]
fn boundary_mesh_chooses_the_mesh_size_from_the_length() {
    let mut circle = plane_circle(0.0, 0.0, 1000.0);
    let (mesh, spacing) = boundary_mesh(&mut circle, 8).unwrap();
    let n = (2.0 * std::f64::consts::PI * 1000.0_f64).ceil() as usize;   // 6284, within the chord sum's rounding
    assert!(mesh.npoint().abs_diff(n) <= 1, "{}", mesh.npoint());
    assert_eq!(circle.mesh_size(), mesh.npoint());
    assert!((spacing - 1.0).abs() < 1e-3, "{spacing}");

    let mut small = plane_circle(0.0, 0.0, 10.0);
    let (mesh, _) = boundary_mesh(&mut small, 8).unwrap();
    assert_eq!(mesh.npoint(), 200);
}

#[test]
fn boundary_mesh_clamps_the_mesh_size() {
    let mut huge = plane_circle(0.0, 0.0, 400_000.0);
    let (mesh, spacing) = boundary_mesh(&mut huge, 8).unwrap();
    assert_eq!(mesh.npoint(), MESHMAX);
    assert!(spacing > 1.0, "{spacing}");
    let mut null = NullRegion::new(BasicFrame::new(2));
    assert!(boundary_mesh(&mut null, 8).is_none());
}
```

The constructors are the crate's own: `CircleBuilder::new(frame, centre)?.radius(r).build()?`, `CmpRegion::new(r1, r2, CmpOperator)?.build()?`, `NullRegion::new(frame)`, `Moc::add_cell(CmpOperator, order, npix)`, `PointSet::from_rows(points)` and `PointSet::zeros(npoint, ncoord)`; the values above are the fixed points.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p starlink-ast --lib regions::moc::tests::`
Expected: FAIL to compile (`mesh_length`, `mesh_scale`, `boundary_mesh`, `MESHMAX` not found).

- [ ] **Step 3: Implement `mesh_length`, `mesh_scale`, `boundary_mesh` and `MESHMAX`**

Downcast the Region through `as_any()` to `CmpRegion`, `Moc` and `PointList` in that order, as C tests `astIsACmpRegion`, `astIsAMoc`, `astIsAPointList` (moc.c:7139-7232).
`2^(maxorder - MaxOrder)` is `f64::powi(2.0, maxorder - k)`, exact for every order the Moc allows.
Cite the C function and line above each function.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p starlink-ast --lib regions::moc::tests::`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/src/regions/moc.rs
SKIP=cargo-clippy git commit -m "Measure a Region's boundary and choose the mesh that traces it"
```

---

### Task 3: The boundary path through `put_cell`, and wiring it into `add_region`

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (`add_region` 3169-3392, `add_pixel_mask`'s conversion error near 3478-3486, `bounds_at_minorder` 3009, `fill_cells` 3557, `put_cell` 3739)
- Test: `crates/starlink-ast/tests/test_moc.rs`

**Interfaces:**
- Consumes: Task 1's `boundary_keys`, `in_boundary`, `CellList::{bkey, brad, boundary}`; Task 2's `boundary_mesh`; `Frame::system_string(&self) -> AstResult<Option<&str>>` (frames/mod.rs:1005; the `SkyFrame` implementation yields `Unknown` for `SkySystem::Unknown`).
- Produces:
  - `enum BState { Centre, Split, Out }` (moc.c `BSTATE_CENTRE 0`, `BSTATE_SPLIT 1`, `BSTATE_OUT 2`).
  - `fn used_children(clist: &CellList, order: i32, ix: &[i64], iy: &[i64]) -> AstResult<Vec<u8>>` (moc.c:11043, `UsedChildren`): for each cell the four child centers `(2*ix - 1 + i, 2*iy - 1 + j)` at `order + 1`, transformed forward then inverse through `clist.maps[order + 1]`; a child is used when the round trip is not bad and `|q - p| < HALF` on both axes; returns the count per cell.
  - `fill_cells(.., boundary: Option<&(PointSet, f64)>)`: one new trailing parameter; when `Some`, `boundary_keys(&mut clist, mesh, minorder, spacing)` runs right after the `CellList` is built.
  - `put_cell` (moc.c:7980-8433) gains the boundary path: `bpath = clist.boundary && order < clist.maxorder` (C's `regtype == 0` is implied because pixel masks never pass a boundary); `npoint = 1` when `order == maxorder || bpath`, else 9; on `bpath`, `used_children` classifies each cell: `0` used gives `Out`, fewer than 4 used or `in_boundary` gives `Split`, else `Centre`; only `Centre` cells whose state is not already known get a test point; `Split` cells subdivide with no inside knowledge; `Out` cells are dropped; the subdivision passes `inorout` only on the nine-point path.
  - `test_moc.rs` helpers `moc_of_region(region: &dyn Region, maxorder: i32, minorder: Option<i32>) -> Moc` (testmoc.c `mocOfRegion`) and `same_cells(a: &Moc, b: &Moc, what: &str)` (testmoc.c:244, `checkSameCells`: `a` non-empty, and the XOR of `a` and `b` has `moc_length` 0).
  - `add_region` / `add_pixel_mask` errors: `ErrorCode::Nocnv` with the messages `"{method}(Moc): Cannot find a Mapping from the coordinate system of the supplied {class} (System={system}) to ICRS."` (moc.c:2857) and `"{method}(Moc): Cannot find a Mapping from the celestial coordinate system of the supplied FrameSet (System={system}) to ICRS."` (moc.c:2345), where `{system}` is the picked sky Frame's `system_string`.

- [ ] **Step 1: Write the failing tests in `test_moc.rs`**

Port testmoc.c's `checkBruteForceCentre` (584-626), `checkSmallCircleDefault` (627-657) and `checkUnknownSystemError` (1187-1240) as three tests, reading the C for every value:

```rust
#[test]
fn check_brute_force_centre() {
    // testmoc.c:584. A Moc at order 8 holding cell 340025; a Circle of radius 2 arcmin at that cell's center.
    // moc_of_region(&circle, 8, Some(8)) has moc_length 1 and test_cell(8, 340025) is true.
}

#[test]
fn check_small_circle_default() {
    // testmoc.c:627. Circle at (30 deg, 20 deg) radius 0.3 deg; MaxOrder 8 with the default MinOrder
    // is non-empty and has the same cells as MinOrder 8 (same_cells).
}

#[test]
fn check_unknown_system_error() {
    // testmoc.c:1187. A SkyFrame with System=Unknown; a Circle with center (0.2, 0.3) and point (0.2, 0.32);
    // a Moc at MaxOrder 8 holding cell (2, 7). add_region fails with ErrorCode::Nocnv and the Moc is
    // unchanged (same_cells against a clone taken before). Then add_pixel_mask of a 2x2 f32 mask of ones
    // through a FrameSet of a 2-D grid Frame, a ZoomMap of 0.001 and that SkyFrame fails with Nocnv and
    // leaves the Moc unchanged.
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p starlink-ast --test regions test_moc::check_`
Expected: `check_brute_force_centre` and `check_small_circle_default` FAIL (the nine-point search drops the center-only cell, moc_length 0 or a differing cell set); `check_unknown_system_error` FAILS on the error code (`Nodef`).

- [ ] **Step 3: Implement `BState`, `used_children` and the boundary path in `put_cell`**

Follow moc.c:7980-8433 branch for branch; the nine-point path's bodies stay as they are.

- [ ] **Step 4: Wire `add_region`**

In order, as moc.c:2559-3060 has them:
1. After the private copy of the picked Region is made and negation cleared: `if picked.mesh_size() < 200 { picked.clear_mesh_size() }` (moc.c:2801), on the copy only.
2. Replace the `Nodef` error at the failed conversion with the `Nocnv` error above (moc.c:2857).
3. `if minorder >= maxorder { oversample = minorder - maxorder; maxorder = minorder; }` and delete the `minorder = maxorder - 1` assignment and any guard that no longer has a C line (moc.c:2890-2900).
4. `bounds_at_minorder` transforms the bounding box from `maxorder` to `minorder` only when `minorder < maxorder`, applying the one-cell margin either way (moc.c:2982-3004); when the two are equal the box is already at the starting order.
5. After `region_beyond_box` has settled the negation and before the inside-test closure borrows `mapped_min`: `let boundary = (minorder < maxorder).then(|| boundary_mesh(mapped_min.as_mut(), maxorder)).flatten();` (moc.c:3037-3043), passed to `fill_cells`.
6. `add_pixel_mask` passes `None` and replaces its `Nodef` error with the FrameSet wording of `Nocnv` (moc.c:2345).

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p starlink-ast --test regions test_moc::`
Expected: the three new tests PASS; `check_oversample_negate` and every other `test_moc` test PASS except `the_default_initial_grid_is_bounded`, which Task 4 tightens (it passes here too since the tolerance is an upper bound).

- [ ] **Step 6: Run the gates that pin the rest of the Moc behavior**

Run: `cargo test -p starlink-ast --test regions` and `cargo test -p starlink-ast --lib regions::moc::`
Expected: PASS. `test_region_moc_add_oracle` is the exhaustive-search capture, identical at both pins, so it must not change; `test_moccds` and `test_stcschan_corpus` pass as they stand.
The design expected `region_moc_add_oracle` and some `cap_` fixtures to need regeneration; the sync to 2cdc7ceb (commit f4db8256, recorded in the report) found every Moc probe and the fixture mirror unchanged, so they are gates here, and a change in any of them is a port defect.

- [ ] **Step 7: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/src/regions/moc.rs crates/starlink-ast/tests/test_moc.rs
SKIP=cargo-clippy git commit -m "Descend the Moc cell grid along a Region's boundary mesh"
```

---

### Task 4: The remaining testmoc.c checks and exact large-Region equality

**Files:**
- Modify: `crates/starlink-ast/tests/test_moc.rs` (`the_default_initial_grid_is_bounded` near 583-620; new tests)
- Reads: `crates/starlink-ast/tests/common/stcs_corpus.rs` (`text_of("adass2010-figure1")`), `reference/starlink-ast/ast_tester/testmoc.c` 659-1186

**Interfaces:**
- Consumes: Task 3's `moc_of_region` and `same_cells`; `StcsChan` as `test_stcschan_corpus.rs`'s `read_doc` builds it (`StcsArea` on, `StcsCoords` and `StcsProps` off); `StcResourceProfile::new(region)` (stc.rs:325); `Frame::convert_to(&mut other, &[]) -> AstResult<Option<FrameSet>>` then `FrameSet::mapping(FrameRef::Base, FrameRef::Current)` (as `test_sky_convert.rs:373` does); `Region::map_region`.
- Produces: thirteen tests named after the C checks, and the two `assert!(ndiff <= 50.0)` lines replaced by exact equality.

- [ ] **Step 1: Port the thirteen checks, each a test reading its C lines for every value**

| Test | testmoc.c | What it pins |
|---|---|---|
| `check_hole_and_island` | 659-710 | big Circle at (100, -20) deg radius 5 deg AND a negated 0.1 deg hole at its center, OR a 0.1 deg island at (107, -20) deg; order 10 default; the Moc, used as a Mapping, maps the hole's center to bad and the island's center to a good point |
| `check_thin_polygon` | 711-746 | a four-point Polygon at longitudes 202, 200, 200, 202 deg with the C latitudes; the point (201, 10) deg is inside; order 10 default equals MinOrder 10 and is non-empty |
| `check_circle_on_seam` | 747-772 | Circle at (0, 0) radius 10 deg; order 9 default equals MinOrder 9 |
| `check_negated_default` | 773-803 | negated Circle at (250, -40) deg radius 10 deg; order 8 default equals MinOrder 8; the Region's `Negated` stays set afterwards |
| `check_caller_mesh_size` | 804-833 | Circle at (300, 60) deg radius 4 deg with `MeshSize` 20; order 9 default equals MinOrder 9; `mesh_size()` is still 20 |
| `check_low_order_default` | 834-860 | Circle at (80, 10) deg radius 40 deg; order 2 default equals MinOrder 2 |
| `check_null_region_moc` | 861-886 | a `NullRegion` in an ICRS SkyFrame at order 6 default gives `moc_length` 0, plus whatever the C checks after |
| `check_stcs_figure` | 887-955 | the three-line `adass2010-figure1` STC-S text read with `StcsArea` on; order 10 default equals MinOrder 10 with `moc_length >= 1000`; order 12 default has `moc_length` 37009 |
| `check_compound_keeps_small_piece` | 956-989 | Circle at (180, 0) radius 60 deg AND a Box with center (239.5, 0) and corner (241, 1) deg; order 10 default equals MinOrder 10 |
| `check_compound_with_moc` | 990-1027 | `moc_of_region` of a Circle at (50, 40) radius 3 deg at 7/7 as a Region, OR a Circle at (54, 40) radius 2 deg; order 10 default equals MinOrder 10 |
| `check_stc_compound` | 1028-1072 | the hole-and-island piece inside an `StcResourceProfile`, OR a Circle at (240, 3) radius 0.5 deg; order 10 default equals MinOrder 10 |
| `check_mapped_nested_compound` | 1073-1124 | FK5 disc at (100, -20) radius 5 deg AND a negated 0.1 deg hole, mapped to Galactic through `convert_to`'s FrameSet with `map_region`, OR a Galactic Circle from the C's `c3` and `r3`; order 10 default equals MinOrder 10 |
| `check_coarse_mesh_size_box` | 1125-1186 | Circle at (100, -20) radius 60 deg plain and with `MeshSize` 5; plain default, coarse default and coarse 8/8 all have the same cells; the coarse Region's `mesh_size()` is still 5 |

Angles in the C are degrees times `AST__DD2R`; the file's `DD2R` constant serves.
`check_stcs_figure` reads the corpus text through `crate::common::stcs_corpus::text_of("adass2010-figure1")`.

- [ ] **Step 2: Tighten `the_default_initial_grid_is_bounded`**

Replace both `assert!(ndiff <= 50.0, ...)` with `assert_eq!(diff.moc_length().unwrap(), 0, ...)` and reword the test's comment so it no longer says a few cells may differ.
`a_large_region_at_high_order_uses_the_complement` keeps its `area <= 100.0` check, as the C does.

- [ ] **Step 3: Run the file**

Run: `cargo test -p starlink-ast --test regions test_moc::`
Expected: PASS, every new test and the tightened one. If `check_stcs_figure` at order 12 takes more than about 60 s in the test profile, note the time in the report; it stays, since it pins the one count the C test pins.

- [ ] **Step 4: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/tests/test_moc.rs
SKIP=cargo-clippy git commit -m "Port the testmoc.c checks of the boundary descent"
```

---

### Task 5: The port against the C Mocs and the CDS sweeps

**Files:**
- Modify: `crates/starlink-ast/tests/test_stcs_moc_oracle.rs`
- Modify: `crates/starlink-ast/tests/test_stcschan_corpus.rs` (`port_moc` 198-202, `every_moc_document_lies_within_the_cds_bracket` 706)
- Modify: `crates/starlink-ast/tests/test_moccds.rs` (module doc 60-76, `dropped_by_corners` 947, `empty_negation` 1016-1031)
- Modify: `crates/starlink-ast/tests/common/stcs_corpus.rs`
- Modify: `docs/issues/c-library-quirks.md` (the RESOLVED MinOrder entry's port paragraph and the nearly-whole-sky entry's sweep sentence)

**Interfaces:**
- Consumes: `cases.rs`'s `CASES` (`Case = (name, order, min_order, length, moc string)`, all orders `i32`), `XORS` (`Xor = (name, order, xor length)`) and `NO_MOC` (name, status, message) tables; `c_moc(case)`, `c_ranges`, `c_cells`, `NO_CONVERSION_TO_ICRS`, `listed`; the corpus test's `read_doc`, `port_moc(region, order: u8)`, `port_cells(name, order)`, `stcs_yes_rows()`, `center_rule_order(doc)` and `CENTER_RULE_EXCLUDED`.
- Produces:
  - `pub fn sky_region(name: &str) -> Box<dyn Region>` in `tests/common/stcs_corpus.rs`: the named corpus document read with `StcsArea` on and `StcsCoords` and `StcsProps` off, panicking with the name if the result is not a Region.
  - In `test_stcs_moc_oracle.rs`: `fn port_moc(name: &str, order: i32, min_order: Option<i32>) -> AstResult<Moc>` and three tests:
    - `the_port_matches_c_at_the_default_min_order`: for every `CASES` row `(name, order, min_order, length, _)`, `port_moc(name, order, None)` has `min_order()` equal to `min_order`, `moc_length()` equal to `length`, and an XOR with `c_moc(row)` of `moc_length` 0.
    - `the_port_matches_c_with_min_order_equal_to_max_order`: for every `XORS` row at order 8, `port_moc(name, 8, Some(8))` XOR the `CASES` row for `(name, 8)` has `moc_length` 0.
    - `the_port_refuses_every_no_moc_row_as_c_does`: for every `NO_MOC` row, `port_moc(name, 8, None)` fails with the code `Nocnv` when `listed(NO_CONVERSION_TO_ICRS, name)` and `Nosky` otherwise, matching the row's status.
  - In `test_stcschan_corpus.rs`: `port_moc` gains a trailing `min_order: Option<u8>` (`Some(order)` reproduces today's exhaustive call, and every existing caller passes it), and a new test `the_default_min_order_matches_the_center_rule_oracle` walks `stcs_yes_rows()` at `center_rule_order(doc)` as `every_sky_region_matches_the_center_rule_oracle` does, asserting that the Moc at the default `MinOrder` has exactly the cells of `port_cells(name, order)`, which that test already holds to the center-rule oracle; `CENTER_RULE_EXCLUDED` applies to both settings alike and its companion is unchanged.
  - In `test_moccds.rs`: `dropped_by_corners` and the `QUIRK_PARENT` heading are deleted; `empty_negation` applies only when no cell center at the order lies in the complement (the `NegateRanges` early return the C still has), so a `only_reference` cell that is not explained by it fails the sweep.

- [ ] **Step 1: Write the three oracle tests and the corpus test**

Run them to see the status before the change: on the pre-Task-3 tree they would fail; on the current tree they are expected to pass, which is the point of the gate. Record in the report which documents they cover.

- [ ] **Step 2: Run the oracle and corpus files**

Run: `cargo test -p starlink-ast --test regions test_stcs_moc_oracle::` and `cargo test -p starlink-ast --test regions test_stcschan_corpus::`
Expected: PASS. A failing document is a port defect to fix in `moc.rs` (with `git commit --fixup` on Task 3's commit) unless a C probe reproduces it, in which case it goes in a named exclusion list with its reason and a companion, and the report says so.

- [ ] **Step 3: Remove the miss explanations from `test_moccds.rs`**

Delete `dropped_by_corners` and the `QUIRK_PARENT` explanation, narrow `empty_negation` as above, and rewrite the module doc lines that describe the parent-cell miss.

- [ ] **Step 4: Run the sweeps**

Run: `cargo test -p starlink-ast --test regions test_moccds::`
Expected: PASS with `sweep_circles` and `sweep_polygons` counting no parent-cell misses.

- [ ] **Step 5: Update the two quirk entries**

In `docs/issues/c-library-quirks.md`, the RESOLVED MinOrder entry's paragraph saying the port still mirrors the old search becomes a statement that the port follows the C since this change, naming the tests of this task; the nearly-whole-sky entry's `sweep_circles` sentence says the sweep now explains only the `NegateRanges` early return.

- [ ] **Step 6: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/tests/test_stcs_moc_oracle.rs crates/starlink-ast/tests/test_stcschan_corpus.rs crates/starlink-ast/tests/test_moccds.rs crates/starlink-ast/tests/common/stcs_corpus.rs docs/issues/c-library-quirks.md
SKIP=cargo-clippy git commit -m "Hold the port's Mocs to the C captures at the default MinOrder"
```

---

### Task 6: Documentation, the timing script and the performance record

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (docs of `add_region`, `add_pixel_mask`, `min_order` / `set_min_order`, the module doc's list of C functions)
- Modify: `docs/audits/c-docs/ledger.tsv` (rows 287 and 294, astAddRegion and MinOrder)
- Modify: `crates/ast-plot-demo/README.md` (line 57, the MinOrder clause)
- Modify: `CHANGELOG.md` (`Unreleased`)
- Modify: `PLAN.md` (section 8's 2cdc7ceb table verdicts; the tracker row for the stage 2 plan)
- Modify: `docs/superpowers/specs/2026-12-06-moc-boundary-descent-validation-design.md` (status line)
- Modify: `tools/oracle_fixtures/time_stcs_moc.sh`
- Modify: `docs/reports/2026-12-06-moc-boundary-descent-validation.md` (new "Stage 2" section)
- Create: `docs/perf/2026-12-07-linux-x86_64-moc-boundary-descent-port.tsv`
- Modify: `docs/perf/README.md`

**Interfaces:**
- Consumes: the C prologues of `astAddRegion` (moc.c:2559) and `MinOrder` (moc.c, the attribute's `astclass` block) at 2cdc7ceb for the Rust docs' substance; `time_stcs_moc.sh`'s engines `c-pr`, `c-pin`, `rust`.
- Produces: `time_stcs_moc.sh` accepts `-` as `<pr-worktree>` and then skips the `c-pr` engine; the perf TSV with the `c-pin` and `rust` rows; the report's stage 2 table and the ratio at each order.

- [ ] **Step 1: Rewrite the Rust docs**

`add_region`: describe the search as the C prologue does (a mesh traced along the boundary chooses which cells to subdivide; cells away from the boundary are tested at their centers; a cell is included when its center is inside; a Region with no usable boundary falls back to the center-and-corner search), with no C citations.
`min_order` / `set_min_order`: the attribute now changes only the time taken, except for a Region whose boundary cannot be traced, and for pixel masks, where a hole or island smaller than a cell at `MinOrder` may be missed.
`add_pixel_mask`: name the nine-point search it keeps.
The module doc's C-function list gains `BoundaryMesh`, `BoundaryKeys`, `InBoundary`, `MeshLength`, `MeshScale`, `UsedChildren`, `CellKey`, `ParentIndex` in `//` comments or the existing provenance block.

- [ ] **Step 2: Update the ledger, the demo README, the CHANGELOG, PLAN.md and the design status**

Ledger rows 287 and 294: drop "until the port follows (PLAN.md section 8, sync to 2cdc7ceb)" and say the Rust docs describe the boundary descent since this change.
Demo README line 57: the MinOrder switch no longer changes the cells, only the time, since the port of PR 124.
`CHANGELOG.md` under `Unreleased`: `Changed` for `Moc::add_region`'s search at the default `MinOrder` (cells as C 2cdc7ceb; `MinOrder` now a performance control for Regions), `Fixed` for the `Nocnv` error with C's message where `Nodef` was reported.
`PLAN.md` section 8: the 2cdc7ceb table's "to port (stage 2)" verdicts become "ported" with the commit; the tracker gains a row for this plan.
Design doc status line: stage 2 done, with the date.

- [ ] **Step 3: Let `time_stcs_moc.sh` run without a PR worktree**

Accept `-` as the first argument; when given, do not set `pr` and omit `c-pr` from the engine list; update the header comment and `tools/oracle_fixtures/README.md`'s line for the script.

- [ ] **Step 4: Time the port against C**

```bash
cd reference/starlink-ast && cmake --build build -j8 && cd ../..   # the Release C at the pin
cargo build --release -p starlink-ast --examples 2>&1 | tail -1
./tools/oracle_fixtures/time_stcs_moc.sh - docs/perf/2026-12-07-linux-x86_64-moc-boundary-descent-port.tsv 12
```

Expected: a TSV with `c-pin` and `rust` rows for every corpus document at the default `MinOrder` at orders 8, 10 and 12, and the exhaustive rows up to 12; the `adass2010-figure1` ratio rust/c-pin at each of 8, 10 and 12 is the number the target is judged by.
The `xor` column of the `rust` rows for `adass2010-figure1` at orders 10 and 12 must read 0, which is the port's exhaustive-against-default check at the orders the test suite cannot afford; the report records those lengths and times.

- [ ] **Step 5: Record the result**

Add the row to `docs/perf/README.md`; add a "Stage 2" section to the report with the headline table (order, C seconds, Rust seconds, ratio) and the geometric mean over the corpus, and the sentence stating whether the 10% target holds at each order.

- [ ] **Step 6: Run the whole suite and the doc build**

Run: `cargo test -p starlink-ast` and `cargo doc -p starlink-ast --no-deps 2>&1 | grep -c warning`
Expected: every program PASS; 0 warnings.

- [ ] **Step 7: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/src/regions/moc.rs docs/audits/c-docs/ledger.tsv crates/ast-plot-demo/README.md CHANGELOG.md PLAN.md docs/superpowers/specs/2026-12-06-moc-boundary-descent-validation-design.md tools/oracle_fixtures/time_stcs_moc.sh tools/oracle_fixtures/README.md docs/reports/2026-12-06-moc-boundary-descent-validation.md docs/perf/2026-12-07-linux-x86_64-moc-boundary-descent-port.tsv docs/perf/README.md
SKIP=cargo-clippy git commit -m "Document the boundary descent and record its timing against C"
```

---

### Task 7: Performance follow-up, only if Task 6 missed the target

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs`
- Modify: `docs/reports/2026-12-06-moc-boundary-descent-validation.md`, the perf TSV and `docs/perf/README.md`

**Interfaces:**
- Consumes: Task 6's ratios; the tests of Tasks 3 to 5 as the bit-exactness gate.
- Produces: the same Mocs faster, or a recorded reason the gap stays.

- [ ] **Step 1: Decide whether this task runs**

If the `adass2010-figure1` ratio at every order is at most 1.10, record "target met" in the report and skip to the end of the plan.

- [ ] **Step 2: Profile the costs outside the algorithm**

Run the `rust` engine under `perf record` on the headline document at order 12 and read the top symbols.
Candidates the design allows: per-chunk `Vec` and `PointSet` allocations in `put_cell` and `used_children` (reuse buffers across orders), `in_boundary`'s neighborhood search (keep the binary search, avoid re-encoding keys per probe), the `Mapping` composition in `mesh_scale` (simplify once per `CmpRegion`).
Nothing changes which points are tested or in which order; the Mocs must stay identical.

- [ ] **Step 3: Re-run the gates and the timing**

Run: `cargo test -p starlink-ast --test regions` and Task 6's Step 4 command writing over the same TSV.
Expected: PASS and the new ratios; update the report's stage 2 table.

- [ ] **Step 4: Commit**

```bash
cargo fmt --all
"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/src/regions/moc.rs docs/reports/2026-12-06-moc-boundary-descent-validation.md docs/perf/2026-12-07-linux-x86_64-moc-boundary-descent-port.tsv docs/perf/README.md
SKIP=cargo-clippy git commit -m "Trim the allocations around the Moc boundary descent"
```

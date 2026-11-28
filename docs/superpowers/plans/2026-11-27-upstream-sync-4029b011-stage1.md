# Upstream sync to `4029b011`, stage 1 (Moc and the sky line) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the port's Moc and sky-line results match the C library at `4029b011`, port the new C checks of `testmoc.c`, `testregions.c` and `testmocchan.c`, add `test_moccds.rs`, which checks the Moc against the CDS HEALPix library computed at test time, regenerate the three Moc probes the pin moved, and close the stage's PLAN.md rows.

**Architecture:** One commit per upstream fix, each C-faithful at C's granularity: `PosToNested`, `RegionBeyondBox` and `PutBox` become functions of their own in `moc.rs`, with `MAXBOX` and `BOXCHUNK` as named constants; the sky-line change is three lines in `skyframe.rs`. Each fix is pinned first by the C test that found it, ported into the existing Rust test files, and then by its probe regenerated whole. The CDS test is a dev-dependency on the `cdshealpix` crate, which computes what the C test holds in tables, over the C test's own cases.

**Tech Stack:** Rust 2024 (`starlink-ast`), `cdshealpix` 0.10.2 as a `[dev-dependencies]` entry, C probes in `tools/oracle_fixtures/` against `reference/starlink-ast/build` (at `4029b011`, rebuilt in stage 0), `check_probes_fresh.sh`.

**Spec:** `docs/superpowers/specs/2026-11-27-upstream-sync-4029b011-design.md` (stage 1 section, "Per-stage method", "Rules settled": the cost of the Moc checks, the CDS library as reference, the Java resync deferred).

## Global Constraints

- Branch `u/timj/sync-c-moc`, created from `u/timj/sync-c-xphmap` at `8d89f65e` (stage 0, pushed for review by the user; it merges first). Never push. Fixups with `git commit --fixup`. Commit messages end with the two lines `Generated with AI` and `Co-Authored-By: SLAC AI`, separated by a blank line. Commit only the task's files (`git add <paths>`); the untracked `roman-linux.txt` and `docs/perf/2026-10-29-linux-x86_64-native.tsv` are the user's.
- Host: SDF, Linux x86_64, bash; `cargo`, `rustc` and the conda env's `cargo-clippy` are on PATH (plain `cargo clippy` fails with a rustc-version mismatch; commit with `SKIP=cargo-clippy` when the hook fails). The reference C build `reference/starlink-ast/build` is at `4029b011`; never reconfigure it.
- Probes are regenerated whole with `./tools/oracle_fixtures/check_probes_fresh.sh --write <probe>` followed by `cargo fmt`, never hand-edited; the fixture list sorts with `LC_ALL=C`. On this host `check_corpus_fresh.sh` needs the `LD_PRELOAD` wrapper from stage 0 (`$HOME/scratch/sync-4029b011/wcsconverter-wrap`); the probe script does not.
- Rust port of C: match C's construction shape and granularity (CLAUDE.md "Before porting a class"); no margin, bound or special case C lacks. The margins and bounds here are C's: `AST__HPXTOL` (`crate::mappings::xphmap::HPXTOL`, 1.0E-12 degrees), `MAXBOX` 262144, `BOXCHUNK` 65536, the 1.0E-10 radian line-end tolerance applied only to lines longer than 2.0E-10. C provenance in `//` comments only; rendered `///` docs name no C file or line.
- The spec's cost rule: the new `testmoc.c` checks go into tier 1 as C has them. A check that is slow where C is fast means the port's algorithm differs from C's; port C's algorithm, do not shrink the case. Only after the algorithm matches may a check that still takes about 30 s or more in the dev profile be marked `#[ignore]` with its measured cost in the reason, and that is reported, not decided, by the implementer.
- The spec's reference rule: C is the oracle for how the port behaves; the CDS library is the check that both behave correctly. A disagreement with the CDS crate that C shares is a C defect for `c-library-quirks.md`, not a port change.
- `cdshealpix` is a `[dev-dependencies]` entry only; nothing from it is copied into the library. It brings about fifteen transitive crates (`png`, `flate2`, `chrono`, `mapproj`, …), which lengthen the first test build; that is the accepted cost of the user's cross-library validation.
- Docs: one sentence per line, American spelling, no C file/line citations in rendered docs. A quirk upstream fixed gets its entry retitled `RESOLVED (upstream <hash>): …` with the index link updated. A user-visible change gets a `CHANGELOG.md` `Unreleased` → `Fixed` entry in the same commit.
- Tests: TDD per task (write or change the test, see it fail, port, see it pass); a new C check lands in the Rust file that already ports its C program, named after what it asserts, with a `///` comment naming the C function. `test_moccds.rs` joins `crates/starlink-ast/tests/regions/main.rs` (`test_area_membership` requires it).
- Stage end: `cargo test -p starlink-ast --no-fail-fast`, `cargo-clippy --workspace -- -D warnings` (and `--all-targets`, clean since stage 0), `cargo fmt --check`, `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps --all-features`, `tools/fixtures/check_mirror.sh`, `./tools/oracle_fixtures/check_c_headers_fresh.sh`, `./tools/oracle_fixtures/check_probes_fresh.sh region_moc_probe region_moc_add_probe region_moc_text_probe mocchan_probe region_polygon_probe region_overlap_probe` (all SAME), `cargo test -p starlink-ast --test meta test_probes_table::`.

## Triage

Read from each commit's diff (`git -C reference/starlink-ast show <hash>`) and the Rust site (2026-11-27). Verdicts: **mirror** (port reproduces old C; invert), **missing** (port new C), **n/a**.

| commit | verdict | what changes | Rust site | task |
|---|---|---|---|---|
| `d926227a` | mirror | `Transform` finds the cell holding a position on the edge of the sky through new `PosToNested` (nearest center, then the cell across an edge within `AST__HPXTOL`); `XyToNested` rejects a negative zero-based index | `moc.rs` `reg_base_inside` rounds and calls `xy_to_nested`; `xy_to_nested` truncates a negative index into facet 0 | 1 |
| `a91c3190` | mirror | `AddRegion` and `AddPixelMask<X>` start at order 0 when MaxOrder is 0, instead of `AST__INVAR` | `moc.rs` `add_region` and `add_pixel_mask`, the `minorder < 0` errors; `test_moc.rs` `check_add_region_order_zero` asserts the error | 2 |
| `09f9773e` | missing | `AddRegion` tests the ring of cells round the bounding box (new `RegionBeyondBox`) and, when the Region extends beyond it, searches the complement and negates; `npix` of a projection's box is a clamped double | `moc.rs` `add_region` after `bounds_at_minorder`; its `npix` is `as i32 as usize` | 3 |
| `78d4c87a` | missing | With MinOrder unset the initial grid starts at a lower order while the box holds more than `MAXBOX` cells; the grid is tested in `BOXCHUNK` chunks by new `PutBox`; MinOrder documented as MaxOrder−5 and the lower start | `moc.rs` `fill_cells` builds the whole box's index lists; no bound; docs of `min_order`, `add_region`, `add_pixel_mask` | 4 |
| `b8263828` | mirror | A string MOC's cells are separated by spaces; commas are still read | `moc.rs` `get_moc_text_for`, the two `format!(",{npix}")` tokens; `test_moc.rs` `string_round_trip`, `test_mocchan.rs` line 59 expect commas | 5 |
| `746873e0` | mirror | `LineIncludes` clamps the cosine and treats a point within 1.0E-10 radians of the end of a line longer than 2.0E-10 as outside it | `skyframe.rs` `sky_line_includes` | 6 |
| `824308df` | test | `testmoccds.c`, tables from cdshealpix 0.10.1 and 0.10.2 | — | 7 |
| `5c990b43`, `404db754` | n/a | PLAN.md, C CLAUDE.md | — | — |

## Review Focus

1. A position exactly at a pole, with any longitude, must be inside a whole-sky Moc at every order up to 27, and so must a position on the meridian between two polar facets at a latitude just under 90 degrees. Pinned in Task 1 by `edge_positions_are_in_a_whole_sky_moc` (orders 0, 3, 13, 27; the six C positions include (225, 90), (0, −90) and (180, 89.9999999)).
2. A Moc with MaxOrder 0 built from a pixel mask, not only from a Region, must hold the cells whose centers are on selected pixels. Pinned in Task 2 by `order_zero_is_accepted` (the 20 by 20 TAN image centered on cell 0's center gives `0/0`).
3. A Region covering far more than a hemisphere at a high order (the 170 degree Circle at order 16) must finish in seconds in the dev profile, since the search covers the complement's box, not the grid. Pinned in Task 3 by `a_large_region_at_high_order_uses_the_complement`, which the implementer times.
4. An explicit MinOrder must never be lowered by the grid bound, and an unset one must still read as its default and test as unset after `add_region`. Pinned in Task 4 by `the_default_initial_grid_is_bounded` (MinOrder reads 5 and `test_min_order()` is false after the default search; the MinOrder 9 search gives the same cells within 50).
5. A string MOC written with commas by an older library must still be read. Pinned in Task 5 by `string_round_trip` (the comma form reads equal to the space form) and the unchanged comma inputs of `test_mocchan.rs`.

---

### Task 1: The cell that holds a position on the edge of the sky

Upstream `d926227a`. C's `Transform` now calls `PosToNested`, which takes the cell with the nearest center and, when the position is within `AST__HPXTOL * 2^order / 45` grid units of a cell edge, also tries the cell across that edge, the first on the sky winning; `XyToNested` returns `INT64_MAX` for a negative zero-based index.

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (`xy_to_nested` at about line 141; `reg_base_inside` at about line 3550; a new `pos_to_nested` beside `xy_to_nested`)
- Modify: `crates/starlink-ast/tests/test_moc.rs`, `CHANGELOG.md`

**Interfaces:**
- Produces: `fn pos_to_nested(order: i32, x: f64, y: f64) -> i64` in `moc.rs` — the nested index of the cell holding the 1-based HPX12 grid position `(x, y)` at `order`, or `i64::MAX` for a bad position or one not on the sky (`// C: moc.c PosToNested`). Task 7's positions check exercises it through `Moc::tran2`.

- [ ] **Step 1: Write the failing test** `edge_positions_are_in_a_whole_sky_moc` in `test_moc.rs` (C `checkEdgePositions`): for each order in `[0, 3, 13, 27]`, a Moc with that MaxOrder and `add_moc_string(CmpOperator::Or, false, -1, "0/0-11")`; `tran2` of the six positions `(90, 60), (225, 90), (0, −75), (180, 89.9999999), (270, −60), (0, −90)` degrees (converted with `PI / 180.0`), forward; every output is not `BAD_VALUE` on either axis, with the order and position in the assertion message.

- [ ] **Step 2: Run it.** `cargo test -p starlink-ast --test regions test_moc::edge_positions_are_in_a_whole_sky_moc` — expected FAIL (a pole or meridian position comes back bad).

- [ ] **Step 3: Implement.** `pos_to_nested` with C's steps: `size = 5.0 * 2^order`, `tol = HPXTOL * 2^order / 45.0`; on each axis `ix[0] = x.round()`, `edge = x.floor() + 0.5`, and if `(x - edge).abs() <= tol` a second candidate `if ix[0] > edge { edge - 0.5 } else { edge + 0.5 }`; try the candidates Y outer, X inner, accepting the first with both indices in `1.0..=size` whose `xy_to_nested(order, ix as i32, iy as i32)` is not `i64::MAX`. In `xy_to_nested`, after the subtraction of one, return `i64::MAX` if either index is negative (keep the wrapping subtraction for a saturated input, and rewrite its doc comment: a negative index is off the grid). In `reg_base_inside`, replace the rounding call with `pos_to_nested(order, p[0], p[1])`.

- [ ] **Step 4: Run** `cargo test -p starlink-ast --test regions test_moc::` — expected PASS, every test.

- [ ] **Step 5: Probe gate.** `./tools/oracle_fixtures/check_probes_fresh.sh region_moc_probe` — expected SAME (Task 1 of stage 0 found this probe unchanged by the range; the port must still match it).

- [ ] **Step 6: CHANGELOG** `Fixed`: a position at a pole, or on a meridian between two polar HEALPix facets, is now inside a Moc that contains it, as in the C library; such positions were reported outside.

- [ ] **Step 7: Commit** `Find the Moc cell that holds a position on the edge of the sky`.

### Task 2: A MaxOrder of zero starts the search at order zero

Upstream `a91c3190`: `minorder` below zero becomes zero in both methods, and each of the twelve cells is then tested only at its center.

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (`add_region` about line 2961, `add_pixel_mask` about line 3175, and the `ErrorCode::Invar` lines of both methods' `# Errors` docs)
- Modify: `crates/starlink-ast/tests/test_moc.rs`, `docs/issues/c-library-quirks.md`, `CHANGELOG.md`
- Regenerate: `crates/starlink-ast/tests/region_moc_add_oracle/cases.rs`

- [ ] **Step 1: Replace `check_add_region_order_zero`** with `order_zero_is_accepted` (C `checkOrderZero`), three parts: a Circle of radius 30 degrees at `(45°, asin(2/3))` added to a Moc with MaxOrder 0 gives cells `"0/0"` (`check_cells`); a Circle of radius 100 degrees about the north pole gives `"0/0-7"`; a 20 by 20 `f32` image of ones read through a FitsChan with `CRVAL1 = 45`, `CRVAL2 = asin(2/3)` in degrees, `CRPIX1 = CRPIX2 = 10.5`, `CDELT1 = −0.1`, `CDELT2 = 0.1`, `CTYPE1 = 'RA---TAN'`, `CTYPE2 = 'DEC--TAN'`, added to a Moc with MaxOrder 0 with `add_pixel_mask` called as the file's `pixel_mask` test calls it (`CmpOperator::Or`, the FrameSet, the value `0.0`, the greater-than operator, no bad value, the data, dims `[20, 20]`; adapt the file's `makeimage` helper for the header), gives `"0/0"`.

- [ ] **Step 2: Run it** — expected FAIL with `ErrorCode::Invar`.

- [ ] **Step 3: Implement**: in both methods replace the `minorder < 0` error with `if minorder < 0 { minorder = 0; }` and C's comment; delete the "MaxOrder and MinOrder are both zero" clause from both `# Errors` lists.

- [ ] **Step 4: Run** `cargo test -p starlink-ast --test regions test_moc::` — expected PASS.

- [ ] **Step 5: Regenerate** `./tools/oracle_fixtures/check_probes_fresh.sh --write region_moc_add_probe`, `cargo fmt`; `git diff` on its `cases.rs` changes only the `REGION_ORDER_ZERO` and `MASK_ORDER_ZERO` cases (stage 0's stale-row note); `cargo test -p starlink-ast --test regions test_region_moc_add_oracle::` — expected PASS.

- [ ] **Step 6: Quirks.** Read the entry `RESOLVED (upstream 28473801): astAddRegion reads out of bounds with MaxOrder 0, …` in `docs/issues/c-library-quirks.md`; if it says the C library now reports `AST__INVAR` for MaxOrder 0, add one sentence that `a91c3190` accepts it and starts at order zero. CHANGELOG `Fixed`: a Moc with MaxOrder 0 accepts a Region or pixel mask.

- [ ] **Step 7: Commit** `Accept a MaxOrder of zero when adding a Region or pixel mask to a Moc`.

### Task 3: A Region beyond the box round its boundary

Upstream `09f9773e`. After the box at `minorder` is found, C tests the ring of cells round it at half-cell spacing (`RegionBeyondBox`); if any test point is inside the Region, the Region is negated and the result negated back, so the search covers the complement, which the box bounds. The box's pixel count is a double clamped at 1.0E18.

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (`add_region`: the `npix` computation about line 2985 and the point after `bounds_at_minorder` about line 3026; new `region_beyond_box` beside `bounds_at_minorder`)
- Modify: `crates/starlink-ast/tests/test_moc.rs`, `CHANGELOG.md`

**Interfaces:**
- Produces: `fn region_beyond_box(region: &dyn Region, map: &dyn Mapping, lbnd: [i64; 2], ubnd: [i64; 2]) -> AstResult<bool>` in `moc.rs` (`// C: moc.c RegionBeyondBox`): `map` takes grid coordinates at the box's order to the Frame `region` is defined in; true if any test point of the ring is inside `region`.

- [ ] **Step 1: Write the failing tests.** `a_large_region_is_the_area_outside_its_boundary` (C `checkLargeRegion`): a Circle of radius 150 degrees about `(0, −90°)`, Moc with MaxOrder 2 and MinOrder 2, `add_region(Or)`, `check_cells(&moc, "0/4-11 1/0-2 4-6 8-10 12-14 2/12 28 44 60")`. `a_large_region_at_high_order_uses_the_complement` (C `checkLargeRegionHighOrder`): `moc` = Moc MaxOrder 16 with the Circle of radius 170 degrees at `(20°, 30°)`; `moc2` = Moc MaxOrder 16 with `"0/0-11"` then `add_region(Xor, Circle radius 10 at (200°, −30°))`; `moc.add_region(Xor, &moc2)`; `cell = 4π (180/π)² 3600² / (12 · 4^16)` square arc-seconds; `moc.moc_area() / cell <= 100.0`.

- [ ] **Step 2: Run them** — expected FAIL (the first gives few cells; the second either gives wrong cells or runs for minutes). Note the second's wall time.

- [ ] **Step 3: Implement.** `region_beyond_box` with C's lattice: in half-cell units `ilo = 2*lbnd[0] − 3`, `ihi = 2*ubnd[0] + 3`, likewise `j`; the test points are every `(0.5 i, 0.5 j)` with `j < jlo + 3 || j > jhi − 3 || i < ilo + 3 || i > ihi − 3` (C skips the interior by jumping `i` to `ihi − 3`); `npoint = 6 (ihi − ilo + 1) + 6 (jhi − jlo − 5)`; transform through `map` then through `region` as a Mapping; true if any first coordinate is not bad. In `add_region`: compute `npix` as C does (`dnpix` in `f64`, `npix = if dnpix < 1.0e18 { dnpix as i64 } else { 1_000_000_000_000_000_000 }`, and `npix_min` an `i64`); after `bounds_at_minorder`, `if region_beyond_box(mapped_min.as_ref(), maps[minorder].as_ref().unwrap(), [b[0], b[1]], [b[2], b[3]])? { mapped_min.negate(); negated = !negated; }` before the `test` closure borrows `mapped_min`.

- [ ] **Step 4: Run** `cargo test -p starlink-ast --test regions test_moc::` — expected PASS; the high-order test finishes in seconds (record the time in the report; the spec's cost rule applies if it does not).

- [ ] **Step 5: CHANGELOG** `Fixed`: a Region covering about half the sky or more is now added to a Moc whole; its cells outside the box round its boundary were left out.

- [ ] **Step 6: Commit** `Find the cells of a Region that extends beyond the box round its boundary`.

### Task 4: The initial grid is bounded and tested in chunks

Upstream `78d4c87a`. When MinOrder is unset, `minorder` is lowered while `minorder > 0 && npix_min > MAXBOX << (2 (maxorder − minorder))`; the cells of the box are passed to `PutCell` in chunks of `BOXCHUNK`, X fastest (`PutBox`). MinOrder's documentation now gives MaxOrder−5 and describes the lower start.

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (constants beside `MXORDHPX`; `add_region` and `add_pixel_mask` after their `npix_min` loops; `fill_cells` about line 3290; docs of `min_order`, `add_region`, `add_pixel_mask`)
- Modify: `crates/starlink-ast/tests/test_moc.rs`, `docs/issues/c-library-quirks.md`, `docs/audits/c-docs/ledger.tsv`, `CHANGELOG.md`

**Interfaces:**
- Produces: `const MAXBOX: i64 = 262144;` and `const BOXCHUNK: i64 = 65536;` (`// C: moc.c MAXBOX`, `BOXCHUNK`); `fn put_box(maps: &[Option<DynMapping>], lbnd: [i64; 2], ubnd: [i64; 2], order: i32, clist: &mut CellList, test: &InsideTest, method: &str) -> AstResult<()>` (`// C: moc.c PutBox`), which `fill_cells` calls in place of building the box's index lists.

- [ ] **Step 1: Write the failing test** `the_default_initial_grid_is_bounded` (C `checkLargeRegionMinOrder`): the Circle of radius 80 degrees at `(20°, 30°)`; `moc` = Moc MaxOrder 10 after `add_region(Or)`: `moc.min_order() == 5` and `!moc.test_min_order()`; `moc2` = MaxOrder 10, MinOrder 5; `moc3` = MaxOrder 10, MinOrder 9; `cell` = the area of an order 10 cell in square arc-seconds as in Task 3; `diff = moc.clone(); diff.add_region(Xor, &moc2)`: `diff.moc_area() / cell <= 50.0`; the same against `moc3`; `moc.moc_length() >= 1000`.

- [ ] **Step 2: Run it** — expected: it passes or fails on cells, and takes long on `moc3` (about a million cells at order 9, all tested at once); record the time. If it passes, the port of the C algorithm below is still required (goal 1 of the spec).

- [ ] **Step 3: Implement.** The two constants; in `add_region` and `add_pixel_mask`, after `npix_min` is known and before `order_maps`: `if !self.test_min_order() { while minorder > 0 && npix_min > (MAXBOX << (2 * (maxorder - minorder))) { minorder -= 1; } }` (both `npix_min` as `i64`). `put_box`: `nx = ubnd[0] − lbnd[0] + 1`, `ncell = nx (ubnd[1] − lbnd[1] + 1)`, `nchunk = min(ncell, BOXCHUNK)`, return if `nchunk <= 0`; for each chunk starting at `icell`, cell `k` has `ix = lbnd[0] + (icell + k) % nx`, `iy = lbnd[1] + (icell + k) / nx`, passed to `put_cell(maps, &ix, &iy, order, clist, test, None, method)`. `fill_cells` calls `put_box(maps, [b[0], b[1]], [b[2], b[3]], minorder, &mut clist, test, method)`.

- [ ] **Step 4: Run** `cargo test -p starlink-ast --test regions test_moc::` — expected PASS, with the Step 2 time reduced (record both). Then `cargo test -p starlink-ast --test regions test_region_moc_add_oracle:: test_region_moc_oracle::` — expected PASS (the chunking changes no cell).

- [ ] **Step 5: Measure once**, as the spec asks: an `#[ignore = "a timing, not a check; run with --release -- --ignored --nocapture"]` test `large_circle_timing` in `test_moc.rs` that prints the wall time of adding the 80 degree Circle to a Moc at MaxOrder 14, 16 and 18 with MinOrder unset; run it as `cargo test -p starlink-ast --release --test regions test_moc::large_circle_timing -- --ignored --nocapture` under `/usr/bin/time -v`, and record seconds and peak resident memory in the report. C's figures were 0.6 s / 51 MB, 1.9 s / 150 MB and 7 s / 570 MB. The ignored test is committed, as `bench_lsst.rs`'s timing is.

- [ ] **Step 6: Docs and ledger.** `min_order` doc: add C's paragraph (when the attribute is unset the two methods start at a lower order if the box would hold more than about 260000 cells at the default; the attribute's value is unchanged; set it to force an order). `add_region` and `add_pixel_mask` docs: the same paragraph in each. `docs/audits/c-docs/ledger.tsv`: the `MinOrder` row's note becomes "default MaxOrder-5, as the header says since upstream 78d4c87a"; the `astAddRegion` and `astAddPixelMask<X>` rows' notes gain "bounded initial grid when MinOrder is unset (78d4c87a)". Quirks: retitle `### The MinOrder documentation gives a default of MaxOrder minus 4` as `### RESOLVED (upstream 78d4c87a): …`, update its index link, and say the header now gives MaxOrder−5 with MinOrder 11 and about 100 arc-seconds. `cargo test -p starlink-ast --test meta test_c_docs_audit::` — expected PASS.

- [ ] **Step 7: CHANGELOG** `Fixed`: with MinOrder unset, adding a large Region or pixel mask to a Moc starts at a lower order when the initial grid would exceed about 260000 cells and tests the grid in chunks, as the C library now does, so memory no longer grows fourfold per order.

- [ ] **Step 8: Commit** `Bound the initial grid of a Moc search and test it in chunks`.

### Task 5: Spaces between the cells of a string MOC

Upstream `b8263828`: `astGetMocText` writes `" %d"` where it wrote `",%d"`; reading accepts both.

**Files:**
- Modify: `crates/starlink-ast/src/regions/moc.rs` (`get_moc_text_for`, the two `format!(",{npix}")` at about lines 2649 and 2669)
- Modify: `crates/starlink-ast/tests/test_moc.rs` (`string_round_trip`), `crates/starlink-ast/tests/test_mocchan.rs` (line 59), `CHANGELOG.md`
- Regenerate: `crates/starlink-ast/tests/region_moc_text_oracle/cases.rs`, `crates/starlink-ast/tests/mocchan_oracle/cases.rs`

- [ ] **Step 1: Change the expectations.** In `string_round_trip`, `mocstr1` becomes `"1/1-2 4 2/12-14 21 23 25 8/"` (still 27 characters) and the comparison stays `assert_eq!(text, mocstr1)`; keep `mocstr2` with its commas and the assertion that the two Mocs are equal, with a comment that the comma form is still read. In `test_mocchan.rs` line 59 the written text becomes `"6/500 7/997 1000-1002 9/\n"`.

- [ ] **Step 2: Run** `cargo test -p starlink-ast --test regions -- test_moc::string_round_trip test_mocchan::` — expected FAIL on the written text.

- [ ] **Step 3: Implement**: both tokens become `format!(" {npix}")`, with C's comment that the MOC recommendation separates elements with spaces.

- [ ] **Step 4: Run** the Step 2 command — expected PASS. Then regenerate `region_moc_text_probe` and `mocchan_probe` with `--write`, `cargo fmt`, and `cargo test -p starlink-ast --test regions test_region_moc_text_oracle:: test_mocchan_oracle::` — expected PASS; `git diff` on both `cases.rs` shows separator changes only.

- [ ] **Step 5: CHANGELOG** `Fixed`: a string MOC written by `Moc::get_moc_string` or a `MocChan` separates cells with spaces, as the MOC recommendation requires and other MOC libraries expect; one with commas is still read.

- [ ] **Step 6: Commit** `Separate the cells of a string MOC with spaces`.

### Task 6: A point at the end of a sky line is outside it

Upstream `746873e0`.

**Files:**
- Modify: `crates/starlink-ast/src/frames/skyframe.rs` (`sky_line_includes` at about line 3388)
- Modify: `crates/starlink-ast/tests/test_regions_c.rs`, `CHANGELOG.md`

- [ ] **Step 1: Write the failing test** `check_polygon_through_vertex` in `test_regions_c.rs` (C `checkPolygonThroughVertex`): for each pole (north first), a Polygon in ICRS with vertices at longitudes `(3 − i) · 90°` for the north pole and `i · 90°` for the south, latitude +60° or −60° (the order that puts the pole inside), built with `PolygonBuilder::new(SkyFrame::new(SkySystem::Icrs), vertices)`; 36 test positions, longitudes `j · 90°` for `j` in 0..4 by latitudes `±{89, 80, 61, 59, 30, 0, −30, −60, −89}` (negated for the south pole); `tran2` forward; a position is inside iff its output is not bad, and must be inside iff `|lat| > 60.5°` and it is in the pole's hemisphere.

- [ ] **Step 2: Run** `cargo test -p starlink-ast --test regions test_regions_c::check_polygon_through_vertex` — expected FAIL (a far-hemisphere position on a meridian is reported inside).

- [ ] **Step 3: Implement**: clamp `t1` to `[−1.0, 1.0]` before `acos`; `let tol = if length > 2.0e-10 { 1.0e-10 } else { 0.0 };` and the finite-line result `t2 < length - tol`; rewrite the function's doc comment to say the end of the line is outside it however the distance rounded.

- [ ] **Step 4: Run** `cargo test -p starlink-ast --test regions test_regions_c:: test_regions::` and `cargo test -p starlink-ast --test frames test_skyframe::` — expected PASS. `./tools/oracle_fixtures/check_probes_fresh.sh region_polygon_probe region_overlap_probe region_mask_probe` — expected SAME (stage 0's captures found no probe moved by this commit).

- [ ] **Step 5: CHANGELOG** `Fixed`: a position on the sky is on the right side of a Polygon's boundary when the line to it from the Polygon's inside point passes through a vertex.

- [ ] **Step 6: Commit** `Treat a point at the end of a sky line as outside it`.

### Task 7: The Moc against the CDS HEALPix library

The port of `testmoccds.c` as `test_moccds.rs`, computing with the `cdshealpix` crate what the C test holds in tables, over the C test's cases.

**Files:**
- Modify: `crates/starlink-ast/Cargo.toml` (`[dev-dependencies]`: `cdshealpix = "0.10.2"` with a comment that it is the reference the Moc is checked against)
- Create: `crates/starlink-ast/tests/test_moccds.rs`; modify `crates/starlink-ast/tests/regions/main.rs` (`mod test_moccds;`)
- Modify: `PLAN.md` (the `testmoccds.c` tracker row)

**Interfaces:**
- Consumes: `cdshealpix::nested::{hash, center, n_hash, cone_coverage_approx, cone_coverage_centers, polygon_coverage}` (angles in radians; `hash(depth: u8, lon, lat) -> u64`; `center(depth, hash) -> (lon, lat)`; a `BMOC`'s `flat_iter()` yields cells at its depth and `flat_iter_cell()` yields `Cell { depth, hash, is_full }`); the port's `Moc::new`, `set_max_order`, `set_min_order`, `add_region`, `add_moc_string`, `get_moc_string`, `tran2`, `CircleBuilder`, `PolygonBuilder`, `SkyFrame::new(SkySystem::Icrs)`, and `test_moc.rs`'s `equal` (copy the helper).
- Produces: the test file's private helpers `unit(lon_deg, lat_deg) -> [f64; 3]`, `separation(a, b) -> f64` (radians, `acos` of the clamped dot product), `moc_of_cells(order, &[u64]) -> Moc` (through `add_moc_string` of `"{order}/{h1} {h2} …"`), `moc_of_region(order, &dyn Region) -> Moc` (MaxOrder = MinOrder = order, `add_region(Or)`).

- [ ] **Step 1: Add the dependency** and `mod test_moccds;`, with an empty test file carrying the AURA header and a module doc naming `ast_tester/testmoccds.c` as the ancestor, the crate version, and the rule that cases are the C test's; `cargo test -p starlink-ast --test regions test_moccds::` builds (expected: 0 tests, PASS).

- [ ] **Step 2: Positions** (C `check_positions`): a table of the `(order, lon, lat)` triples of `positions[]` in `testmoccds.c`, copied without their cell lists. For each: `d = 1.0e-3 · 58.6323° / 2^order` in radians; the admissible cells are `hash(order, lon, lat)` of the position and of the eight positions displaced by `d` along east, north and the four diagonals in the tangent plane at the position (unit vector plus `d` times the local east and north unit vectors, renormalized, converted back; at a pole the local east is taken along longitude 0); `in = moc_of_cells(order, &cells)` must contain the position (`tran2` forward not bad) and `out` = the same string MOC added with `negate = true` must not. Expected after writing: PASS (Task 1 made it so); if a position fails, the C-vs-CDS question goes in the report.

- [ ] **Step 3: Cones** (C `check_cones`): a table of the `(order, lon, lat, radius)` degrees of `cones[]`. For each, candidates are every cell `0..n_hash(order)` when `12 · 4^order <= 2^20`, else `cone_coverage_approx(order, lon, lat, radius).flat_iter()` with an assertion that `radius < 90°` there; expected = candidates whose `center` is within `radius` (`separation < radius`); assert no candidate center has `|separation − radius| < 1.0e-6°` (the C test's selection rule, which keeps every expectation clear of rounding); when `radius < 90°`, assert the expected set equals `cone_coverage_centers(order, …)`'s flat set (the 0.10.2 claim the C test records); then `assert!(equal(&moc_of_region(order, &circle), &moc_of_cells(order, &expected)))`, printing both as string MOCs on failure.

- [ ] **Step 4: Polygons** (C `check_polys`): a table of the `(order, vertices)` of `polys[]` (longitude, latitude pairs in degrees). For each, vertices as unit vectors; the polygon's orientation is the sign of `dot(v2, cross(v0, v1))`; assert convexity (every vertex is on that side of every edge it is not on); candidates = `polygon_coverage(order, &verts_radians, true).flat_iter_cell()`; expected = candidates whose center is on the polygon's side of every edge's great circle (`dot(c, cross(v_i, v_{i+1}))` has the orientation's sign for all `i`); assert every `is_full` candidate is expected and no center is within `1.0e-6°` of an edge's great circle; then the same `equal` check against `moc_of_region(order, &polygon)` with `PolygonBuilder`.

- [ ] **Step 5: Text** (C `check_text`): `cds_ascii` and `cds_json` literals copied; `moc_of_region(3, Circle radius 25° at (123.4°, −56.7°))` equals the Moc from each literal (`add_moc_string(Or, false, -1, …)`); `get_moc_string(false)` contains no `,` and reads back equal.

- [ ] **Step 6: Run** `cargo test -p starlink-ast --test regions test_moccds::` — expected PASS, in seconds. A failure in Steps 3 or 4 that C shares (check with the C test's table for that case) is a C defect: record it in `c-library-quirks.md` with the case, and report it; do not change the port.

- [ ] **Step 7: PLAN tracker** row `testmoccds.c`: `crates/starlink-ast/tests/test_moccds.rs | ported <date>, computing the reference with cdshealpix 0.10.2 at test time over the C test's 20 positions, 65 Circles and 12 Polygons`.

- [ ] **Step 8: Commit** `Check the Moc against the CDS HEALPix library`.

### Task 8: Record stage 1 and run the gates

**Files:**
- Modify: `PLAN.md` (§8 "In progress: sync to `4029b011`": the stage table, the stale-probe rows, the ledger row, the PR 107 table; the migration tracker rows for `testmoc.c`, `testregions.c`, `testmocchan.c`), `CHANGELOG.md` (check the six `Fixed` entries read as one list)

- [ ] **Step 1: Gates** from Global Constraints: all pass. Also `./tools/oracle_fixtures/check_corpus_fresh.sh` through the wrapper and `check_simplify_fresh.sh` — expected as stage 0 left them (no `card` verdicts).

- [ ] **Step 2: PLAN.md.** Stage table: stage 1 `done <date>`. Stale rows `region_moc_add_probe`, `region_moc_text_probe`, `mocchan_probe`: "regenerated. Closed", stage 1. Ledger row: "re-reviewed; the Rust docs carry the bounded-grid paragraph and MaxOrder−5. Closed". PR 107 table: each of the six rows marked ported with its task's commit subject. A stage 1 paragraph in the shape of stage 0's: the six fixes, the new checks ported (`checkEdgePositions`, `checkLargeRegion`, `checkLargeRegionHighOrder`, `checkLargeRegionMinOrder`, `checkOrderZero`, `checkPolygonThroughVertex`, the separator change), `test_moccds.rs`, the Task 4 timings, and the gates. Tracker rows for `testmoc.c`, `testregions.c` and `testmocchan.c`: the checks added at `4029b011` ported in stage 1.

- [ ] **Step 3: Commit** `Record stage 1 of the 4029b011 sync in PLAN.md`.

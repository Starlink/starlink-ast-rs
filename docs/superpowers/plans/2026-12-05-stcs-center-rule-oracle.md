# STC-S Center-Rule Oracle and CDS Bracket Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Check every corpus Moc exactly against an independent center-rule oracle, bound it by the CDS full-in and overlap sets instead of a boundary-ring tolerance, show that bracket in the demo, and correct the performance note that compared the two rules as if they were one.

**Architecture:** The CDS `moc` crate's `stcs2moc` rasterizes with the approximate overlap rule (`cone_coverage_approx` at `delta_depth` 2), which admits false positives by design, while AST adds the cells whose centers lie inside the Region, the rule cdshealpix names `cone_coverage_centers`.
The corpus test therefore tolerates differences in the ring either side of the CDS boundary, which is exactly where the two rules disagree, so it cannot see a wrong cell there.
Two visitors over the `stc-s` parse tree replace that tolerance.
`CenterRule` turns a document's space sub-phrase into a predicate on a sky position, built from plain spherical geometry and cdshealpix's public `Polygon`, and evaluates it at the center of every HEALPix cell at the order; its set must equal AST's Moc cell for cell.
`CdsBracket` mirrors `stcs2moc`'s cdshealpix calls but keeps the BMOC flags, giving the cells CDS finds fully inside and the cells it finds overlapping; AST's set must contain the first and sit inside the second.
A scratch prototype (`/lscratch/timj/stcs19/port/src/bin/cmp_centers.rs`) showed zero differing cells for Circle, PositionInterval, Polygon, Ellipse, Box and the two `adass2010-figure1` compounds at orders 8, 10 and 12, and the bracket holding for every shape.
The `.moc` files stay what `stcs2moc` makes; a `.fullin.moc` file per `moc=<order>` row carries the full-in set so the demo can draw the bracket without the CDS crates.

**Tech Stack:** Rust 2024; dev-dependencies `stc-s` 0.1, `moc` 0.19, `cdshealpix` 0.10.2 (tests of `starlink-ast` only); egui demo in `crates/ast-plot-demo`.

**Specs:** `docs/superpowers/specs/2026-12-02-stcschan-design.md` (corpus and its CDS comparison, amended by Tasks 2 and 3) and `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md` (demo, amended by Task 4).

## Global Constraints

- Never push to a remote; never `git add -A`; stage files by name; never stage the submodule gitlink `reference/starlink-ast` (the superproject pin stays `37f52a20`); never commit `docs/perf/2026-10-29-linux-x86_64-native.tsv`, `roman-linux.txt`, build directories or `.superpowers/`.
- Before any commit inside `reference/starlink-ast`: `git fetch origin --prune`, confirm the local `u/timj/stcs-corpus` is at `origin/u/timj/stcs-corpus` (expected `bf4cf033`) or rebase onto it, and commit on top; another agent pushes that branch from `/sdf/home/t/timj/WORK/ast`, which is never touched.
- Before every commit: `cargo fmt --all`; `"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings`; commit with `SKIP=cargo-clippy`; every commit message ends with the two lines `Generated with AI` and `Co-Authored-By: SLAC AI` as separate paragraphs.
- The fixture tree `crates/starlink-ast/tests/fixtures/stcs/` and `reference/starlink-ast/ast_tester/fixtures/stcs/` is one tree: every file added or changed goes to both, byte for byte, in the same change; the C tree is the source and its README says so.
- The CDS crates (`stc-s`, `moc`, `cdshealpix`) are used only in `starlink-ast` tests; `crates/ast-plot-demo/Cargo.toml` gains no dependency.
- No skip mode in a data-driven test: a case that cannot be compared goes in a named exclusion list with a per-case reason, with a companion test that fails when it starts passing.
- No tolerance, threshold or iteration count without a C analogue; the oracle compares cell sets exactly.
- Rendered Rust docs carry no C file or line citations and no internal C names; provenance goes in `//` comments.
- Prose documents use one sentence per line and American English spelling; the C report copy follows the same rule.
- Every new source file opens with the two `Copyright 2026 Association of Universities for Research in Astronomy (AURA)` and `SPDX-License-Identifier: LGPL-3.0-or-later` comment lines.
- A test file belongs to an area program (`crates/starlink-ast/tests/regions/main.rs`); shared helpers live under `crates/starlink-ast/tests/common/` as `common/mod.rs` does.

## Review Focus

1. A document whose Region AST reads correctly but whose cells the center rule and AST disagree on at the cell's exact boundary: the oracle must report the cell and its center, not a count, so a last-bit disagreement is diagnosable (Task 2 failure message).
2. A new corpus row with a frame other than ICRS, a `Convex`, or a `Position` with no area: the oracle must fail loudly with the construct named, never silently pass by skipping the row (Task 2 visitor errors and the coverage assertion).
3. A `.fullin.moc` file edited by hand or left stale after a CDS crate upgrade: the test must regenerate the set and require the file to match, as it does for `.moc` (Task 3).
4. The demo at an order other than the row's: the bracket layers must stay unavailable, as the single CDS layer is today (Task 4 keeps `cds_available`).
5. The report's same-rule timings must name the build they were measured in; a reader comparing them with the C column must not take a release-build port number for a C number (Task 1).

---

### Task 1: Correct the performance note in both report copies

**Files:**
- Modify: `docs/reports/2026-12-02-stcschan-c-defects.md` (section "Performance note: astAddRegion with MinOrder equal to MaxOrder", and the summary line that names it if it quotes a speed factor)
- Modify: `reference/starlink-ast/docs/issues/2026-12-02-stcschan-c-defects.md` (same section; a commit on the submodule branch `u/timj/stcs-corpus` on top of `origin/u/timj/stcs-corpus`)

**Interfaces:**
- Consumes: nothing.
- Produces: the two report copies with identical section text.

- [ ] **Step 1: Replace the cross-rule claims**

Delete the sentence "CDS admits every cell the Region overlaps, where AST admits the cells whose centers lie inside it, so the cell counts are comparable but not equal." and observation 3 ("CDS's `stcs2moc` is 8 to 12 times faster ... descends only through the cells that are partly inside.").
In their place, after the table, write one paragraph stating: the CDS column is not a same-rule comparison; `stcs2moc` rasterizes with cdshealpix's `cone_coverage_approx` at two orders deeper, the overlap rule as an upper approximation that admits false positives by design; AST's rule is the center rule, which cdshealpix names `cone_coverage_centers`; the two sets differ in the cells along the boundary, so the CDS cell counts bound AST's rather than match them, and the thousand-fold factor compared different work.
Then add a same-rule table with these rows, each the Rust port in a release build (the C library measured within a few percent of the port on the rows of the first table) against a center-rule search built on cdshealpix (its native `cone_coverage_centers` for a cone; for the other shapes the overlap cells filtered by a center test):

| Document or shape | Order | AST, MinOrder = MaxOrder (s) | Center-rule search (s) | Ratio |
|---|---|---|---|---|
| `Circle ICRS 10 20 1` | 12 | 0.0156 | 0.00037 | 42 |
| `polygon` | 10 | 0.151 | 0.0034 | 45 |
| `adass2010-figure1-nobox` | 10 | 4.43 | 0.31 | 14 |
| `adass2010-figure1` | 8 | 0.79 | 0.045 | 18 |

State that both columns give the same cells, with no differing cell in any row.
Keep observation 1 and the suggestion to the maintainers as they are, but change the suggestion's closing sentence to say the exhaustive mode would then cost within a small factor of a hierarchical center-rule search instead of "about what the default search costs".

- [ ] **Step 2: Extend observation 2**

Add to observation 2 the sentence: with the default MinOrder, `Circle ICRS 10 20 1` at MaxOrder 8 gives a Moc of no cells at all, in C and in the port, because no cell center at MinOrder 3 lies inside a circle of radius one degree.

- [ ] **Step 3: Check the summary**

If the report's summary line for the section quotes a speed factor or "CDS", reword it to "AST's exhaustive mode is 14 to 45 times slower than a hierarchical search of the same rule".

- [ ] **Step 4: Commit both copies**

Port copy: `git add docs/reports/2026-12-02-stcschan-c-defects.md` and commit with the subject "Correct the performance note: CDS stcs2moc uses the overlap rule, not AST's center rule".
C copy: in `reference/starlink-ast`, fetch, confirm the branch is at `origin/u/timj/stcs-corpus`, `git add docs/issues/2026-12-02-stcschan-c-defects.md`, commit with the subject "docs/issues: correct the performance note's CDS comparison to the same rule".
Verify with `diff` that the two files' section text is identical.

### Task 2: The center-rule oracle

**Files:**
- Create: `crates/starlink-ast/tests/common/stcs_oracle.rs` (declared from `crates/starlink-ast/tests/common/mod.rs` the way its other helpers are, with whatever dead-code allowance that file uses for helpers one area does not call)
- Modify: `crates/starlink-ast/tests/test_stcschan_corpus.rs`
- Modify: `crates/starlink-ast/tests/fixtures/stcs/README.md` and `reference/starlink-ast/ast_tester/fixtures/stcs/README.md` (one sentence each, identical)
- Modify: `docs/superpowers/specs/2026-12-02-stcschan-design.md` (the CDS comparison rule near line 293)

**Interfaces:**
- Consumes: `read_doc(text, true, false, false)` from `test_stcschan.rs`; `Moc::get_cell`, `Moc::moc_length` as `ast_moc` uses them.
- Produces: `pub fn center_rule_cells(text: &str, order: u8) -> Result<BTreeSet<u64>, OracleError>` giving the NESTED indices at `order` of the cells whose centers the document's area contains; `pub fn flat_cells(moc: &Moc, order: u8) -> BTreeSet<u64>` flattening a Moc's `(order, npix)` cells to `order`; `pub enum OracleError` naming the unsupported construct or frame.

- [ ] **Step 1: Write the failing test**

In `test_stcschan_corpus.rs` add `every_sky_region_matches_the_center_rule_oracle`.
For every corpus row with `stcs=yes` whose area reads to a Region, take `order` as the row's `moc=<order>`, or `REFUSAL_ORDER` for `moc=-`.
Build AST's cells with `ast_moc` and `flat_cells` and the oracle's with `center_rule_cells`.
Assert the two sets are equal; on failure name the document and list up to ten cells in each difference with the cell's center in degrees from `cdshealpix::nested::center`.
Rows in `CENTER_RULE_EXCLUDED: &[(&str, &str)]` are skipped here and checked by the companion test `every_center_rule_exclusion_still_differs`, which fails when an excluded document's sets become equal.
The initial exclusions are `allsky`, `allsky-fillfactor` and `union-allsky` (AllSky reads as a negated NullRegion, whose Moc C makes empty, defect 11) and `timeinterval-allsky` (the Interval's sky axes are unbounded, and C makes its Moc empty).
Assert also that every row with `stcs=yes` that reads to a Region is either compared or excluded; a row in neither is a failure.

- [ ] **Step 2: Run it to see it fail**

Run: `cargo test -p starlink-ast --test regions test_stcschan_corpus::every_sky_region_matches_the_center_rule_oracle`
Expected: compile failure, `center_rule_cells` not found.

- [ ] **Step 3: Implement `CenterRule` in `stcs_oracle.rs`**

Parse with `stc_s::Stc::parse::<nom::error::VerboseError<&str>>(text.trim())`, requiring an empty remainder, and drive `stc.accept(VoidVisitor, CenterRule::new(order), VoidVisitor, VoidVisitor)`, taking the `space` result as `stcs2moc` in `moc` 0.19.3's `deser/stcs.rs` does.
`CenterRule` implements `stc_s`'s `SpaceVisitor` with `C = CenterRule` implementing `CompoundVisitor`, `Value = Pred` where `pub type Pred = Box<dyn Fn(f64, f64, [f64; 3]) -> bool>` takes a longitude and latitude in radians and the matching unit vector.
`new_compound_visitor` rejects every frame but ICRS and every flavor but spherical 2-d, with `OracleError::Frame(String)`.
Predicates, with every STC-S value in degrees converted to radians:
  - AllSky: true.
  - Circle (`pos[0..2]`, `radius`): the angle between the center and the point, `atan2(|c × p|, c · p)`, is at most the radius.
  - Ellipse (`pos`, `radius_a`, `radius_b`, `pos_angle`): the point projects onto the plane tangent at the center (SIN projection, the point on the visible hemisphere), the projected coordinates are rotated by `theta = pi/2 - pos_angle`, and `(u / sin a)^2 + (v / sin b)^2 <= 1`; this is the ellipse the CDS crates use, and it agrees with AST's Ellipse cell for cell.
  - Box (`pos`, `bsize` of exactly two values, else `OracleError::Unsupported`): four great circles, each through the point half a size from the center along a cardinal bearing (`bsize[0]/2` east and west, `bsize[1]/2` north and south) and perpendicular to that bearing; with `e` that point and `t = normalize(c × e) × e`, the point is inside when `t · p <= 0` for all four; this is the Box as the STC-S reader builds it, from the intersections of those circles.
  - Polygon (`pos` pairs): `cdshealpix::sph_geom::Polygon::new(Box<[LonLat]>)` and `contains(&Coo3D::from_sph_coo(lon, lat))`.
  - Convex: `OracleError::Unsupported("Convex")`.
  - Not, Union, Intersection, Difference: `!a`, any, all, `a && !b`.
  - PositionInterval: `lo_hi_limits` as `[lo_lon, lo_lat, hi_lon, hi_lat]` groups, each a zone `lo_lon <= lon <= hi_lon && lo_lat <= lat <= hi_lat`, their union; a group with `hi < lo` is `OracleError::Unsupported`.
  - Position with no area: `OracleError::NoArea`.
`center_rule_cells` evaluates the predicate at the center of every cell `0..12 << (2 * order)` from `cdshealpix::nested::center(order, h)`; the centers and unit vectors of an order are computed once per process and shared.

- [ ] **Step 4: Run the test and the whole corpus file**

Run: `cargo test -p starlink-ast --test regions test_stcschan_corpus::`
Expected: PASS, with the oracle test's wall time reported; note it in the report.
Expected cell counts at order 8 from the prototype: `adass2010-figure1` 77049, `adass2010-figure1-nobox` 46645, `polygon` 1852, `ellipse` 476.

- [ ] **Step 5: README and spec**

In both README copies, after the `.moc` comparison paragraph, add: "Every row with `stcs=yes` whose area reads to a Region is also compared cell for cell, at its `moc` order or at order 8, with a center-rule oracle in `tests/common/stcs_oracle.rs`, which evaluates the document's shapes with plain spherical geometry at the center of every HEALPix cell; the four AllSky rows are excluded by name in `CENTER_RULE_EXCLUDED` because C makes their Moc empty."
In the spec, under the CDS comparison rule, record the oracle and why the ring tolerance was insufficient, in two or three sentences.

- [ ] **Step 6: Commit**

Commit the port files and the submodule README separately (the submodule commit on top of `origin/u/timj/stcs-corpus`), subjects "Check every corpus Moc cell for cell against a center-rule oracle" and "fixtures/stcs: README names the Rust port's center-rule oracle".

### Task 3: The CDS bracket and the `.fullin.moc` files

**Files:**
- Modify: `crates/starlink-ast/tests/common/stcs_oracle.rs` (add `CdsBracket`)
- Modify: `crates/starlink-ast/tests/test_stcschan_corpus.rs`
- Create: `crates/starlink-ast/tests/fixtures/stcs/<name>.fullin.moc` for each of the 20 `moc=<order>` rows, and the same files in `reference/starlink-ast/ast_tester/fixtures/stcs/`
- Modify: both `README.md` copies; both `corpus.txt` copies only if the port's is stale against the C tree's (copy the C tree's byte for byte)
- Modify: `docs/superpowers/specs/2026-12-02-stcschan-design.md` (the `.moc` bullet near line 212 and the comparison rule near line 293)

**Interfaces:**
- Consumes: `stcs2moc`, `RangeMOC` as the test uses them; the `.moc` ASCII writer `write_expectations` uses.
- Produces: `pub fn cds_bracket(text: &str, order: u8) -> Result<(RangeMOC<u64, Hpx<u64>>, RangeMOC<u64, Hpx<u64>>), OracleError>` returning `(full, overlap)` at `order`.

- [ ] **Step 1: Write the failing tests**

Replace the boundary-ring comparison in `compare` and `every_moc_document_agrees_with_cds_up_to_the_boundary_ring` with `every_moc_document_lies_within_the_cds_bracket`: for each `moc=<order>` row not in `CDS_MOC_EXCLUDED`, `full` is a subset of AST's set and AST's set is a subset of `overlap`, both exact, with the offending cells listed on failure; `overlap` equals `stcs2moc(order, Some(CDS_DELTA_DEPTH), text)` and the `.moc` file; `full` equals the `.fullin.moc` file.
Keep `CDS_MOC_EXCLUDED` and its companion test, rewording the reasons to the bracket ("the CDS full-in set is the whole sky where C makes the Moc empty").
Add `{name}.fullin.moc` to the expected-files set so a stray or missing file fails.
Delete `Comparison::ring`, `external_border` and `internal_border` uses, and the "boundary ring" wording in the file's module doc.

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p starlink-ast --test regions test_stcschan_corpus::`
Expected: compile failure on `cds_bracket`, or missing `.fullin.moc` files.

- [ ] **Step 3: Implement `CdsBracket`**

A second `SpaceVisitor`/`CompoundVisitor` pair in `stcs_oracle.rs` with `Value = cdshealpix::nested::bmoc::BMOC`, mirroring `moc` 0.19.3's `Stc2Moc` call for call: `BMOC::new_allsky`, `cone_coverage_approx_custom(depth, 2, ...)`, `elliptical_cone_coverage_custom(depth, 2, ...)` with the same parameter conversion `Stc2Moc::visit_ellipse` performs, `box_coverage` as `visit_box` performs it (a Box row has no `.moc`, so this arm is for parity, and a comment says it is the CDS box, not the STC-S reader's), `polygon_coverage(depth, vertices, true)`, `zone_coverage` or-ed per interval group, and `BMOC::not`, `or`, `and`, with Difference as `Stc2Moc::visit_difference` composes it.
Read the crate source in `~/.cargo/registry/src/*/moc-0.19.3/src/deser/stcs.rs` for those conversions and reproduce them in this repo's own words; copy no text.
`cds_bracket` flattens the BMOC's cells to `order`: `full` from the cells whose `is_full` flag is set, `overlap` from all, each as a `RangeMOC` through `RangeMOC::from_fixed_depth_cells` or the constructor `ast_moc` uses.

- [ ] **Step 4: Write the `.fullin.moc` files**

Extend `write_expectations` to write `{name}.fullin.moc` beside `{name}.moc` in the same ASCII form.
Run: `STCS_CORPUS_WRITE=1 cargo test -p starlink-ast --test regions test_stcschan_corpus::write_expectations -- --ignored`
Copy the 20 new files to `reference/starlink-ast/ast_tester/fixtures/stcs/`.
Confirm no other expectation file changed (`git status` in both trees shows only the new files; if `write_expectations` rewrites a `.moc` differently, stop and report).

- [ ] **Step 5: Run the corpus tests in both libraries**

Run: `cargo test -p starlink-ast --test regions test_stcschan_corpus::`
Expected: PASS.
Run the C corpus tests on the submodule tree: `R=$PWD/reference/starlink-ast/build; export LD_PRELOAD="$R/libast_pal.so.9:$R/libast_cminpack.so.9"; LD_LIBRARY_PATH= ctest --test-dir "$R" -R 'stcs_corpus_|teststcschan_c'`
Expected: 58 of 58 pass; if a C-side test enumerates a row's files and rejects the new one, extend that test on the submodule branch and report the change.

- [ ] **Step 6: README, corpus.txt and spec**

If the port's `README.md` or `corpus.txt` differs from the C tree's, copy the C tree's over it first, byte for byte, and say so in the commit message.
Then edit the C tree's README and copy it to the port: add the bullet "`<name>.fullin.moc`: the cells the CDS crates find fully inside the document's region at that order, in the same ASCII form, written by the Rust port with the `.moc` file" after the `.moc` bullet, and replace the boundary-ring paragraph with the bracket rule: AST's Moc at the row's order contains every cell of the `.fullin.moc` file and lies within the `.moc` file, both exactly, since a cell whose center is inside overlaps the region and a cell fully inside has its center inside.
Amend the spec's `.moc` bullet and comparison rule to match.

- [ ] **Step 7: Commit**

Port: tests, oracle, fixtures, README, corpus.txt if copied, spec; subject "Bound every corpus Moc by the CDS full-in and overlap sets instead of a boundary ring".
Submodule, on top of `origin/u/timj/stcs-corpus`: the 20 files and the README (and any C test change); subject "fixtures/stcs: the CDS full-in set of each MOC row, and the bracket rule".

### Task 4: The bracket in the demo

**Files:**
- Modify: `crates/ast-plot-demo/src/cases_stcs.rs` (`cds_moc` becomes `cds_overlap` and `cds_fullin`, both `include_str!` of the fixture files; the `MOCS` table gains the `.fullin.moc` texts)
- Modify: `crates/ast-plot-demo/src/moc_layer.rs` (`differences` becomes `bracket_violations(ast: &Moc, fullin: &Moc, overlap: &Moc) -> AstResult<(Moc, Moc)>` returning the cells of `fullin` not in `ast` and the cells of `ast` not in `overlap`)
- Modify: `crates/ast-plot-demo/src/stcs_view.rs` (`cds_moc_layer` draws the full-in cells filled in the CDS color and the overlap-only cells, `overlap` minus `fullin`, as outlines; `StatusCounts` gets `below_fullin` and `above_overlap` in place of `ast_only` and `cds_only`; the status reads "CDS bracket: N below full-in, M above overlap")
- Modify: `crates/ast-plot-demo/README.md` (section "STC-S regions and MOCs": the checkbox is "CDS bracket", what the two CDS renderings mean, the status wording, and that both counts are zero for every corpus row)
- Modify: `docs/superpowers/specs/2026-12-03-stcs-moc-demo-design.md` (the CDS MOC toggle bullet and the layer section)

**Interfaces:**
- Consumes: Task 3's `.fullin.moc` files; `cell_polygons`, `cell_shapes`, `read_cds_moc` as today.
- Produces: nothing downstream.

- [ ] **Step 1: Update the tests first**

Rename and rewrite the `differences` tests as `bracket_violations` tests: a Moc equal to `fullin` and inside `overlap` gives two empty Mocs; a Moc missing a `fullin` cell reports it below; a Moc with a cell outside `overlap` reports it above.
Keep `the_cds_layer_is_offered_only_at_its_order` and make it read both texts.
Add a test over every corpus case with both texts: `bracket_violations` of the AST Moc at the row's order is `(empty, empty)`.

- [ ] **Step 2: Run to see them fail, implement, run to see them pass**

Run: `cargo test -p ast-plot-demo`
Expected after implementing: PASS, 0 failed.

- [ ] **Step 3: Run the demo once**

Run: `cargo run --release -p ast-plot-demo -- moc adass2010-figure1-nobox 8` (or the `moc` subcommand's current form; see the README) and confirm the status line reports zero below and zero above.

- [ ] **Step 4: Commit**

Subject "Show the CDS full-in and overlap bracket in the demo instead of a single CDS layer".

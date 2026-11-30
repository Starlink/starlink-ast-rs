# Plot3D Stage 1: Plot3D as an Object — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

Revised 2026-11-29 for the approved design: the Native oracle is the mirrored `fixtures/plot3d/` dumps, the two Plot3D defects are fixed upstream (Starlink/ast PR 118) so the port follows the fixed C, and the Plot3D parts of the already-ported C tests land here.

**Goal:** A `Plot3D` that can be built, configured and saved exactly as C's: construction from a Frame or FrameSet with a 3D graphics box and base box, the three inner Plots C builds, C's FrameSet overrides, every attribute with C's defaults and forwarding, the attribute-string layer, and Native save and load byte for byte with C, including the loader's validation. No drawing.

**Architecture:** C's Plot3D is a Plot whose own Plot part is a dummy 2D Plot with its FrameSet rebuilt around a 3D `GRAPHICS` Frame (`astInitPlot3D_`), plus three ordinary 2D Plots, one per face of the graphics cube, built from FrameSets that `SplitFrameSet` cuts out of the supplied one with `astGetMapping`, `astSimplify`, `astMapSplit` and `astPickAxes`, which is why stage 0 (a CmpFrame as a Mapping) comes first: a Plot3D over a Region puts CmpFrames of Regions in its side planes.
The Rust `Plot3D` holds its Plot part and the three inner Plots by value (`Plot` is `Clone`), and implements `Frame` and `Mapping` by forwarding to the Plot part's FrameSet, as a generated file like `plot/forward.rs`; its `transform` is the FrameSet's, not Plot's normalizing and clipping one.
Plot attributes set on a Plot3D are stored on its Plot part and forwarded to the inner Plots by C's table; an unset per-axis attribute reads from the inner Plot that labels the axis.

**Tech Stack:** Rust 2024, `starlink-ast`; C probes against the reference `libast` built with `-ffp-contract=off`, the `grflog` recipe (nothing in this stage draws, so the stub `grf3d` is enough).

**Spec:** [`docs/superpowers/specs/2026-11-22-plot3d-design.md`](../specs/2026-11-22-plot3d-design.md), "Plot3D", "C changes since the first draft" and stage 1; [`2026-10-30-plot-design.md`](../specs/2026-10-30-plot-design.md) for the Plot conventions this follows.

## Global Constraints

- Branch `u/timj/plot3d`, which carries stage 0 and, by the user's decision of 2026-11-29, every later stage of this port; one PR per stage is replaced by one branch reviewed stage by stage.
- Precondition: the `reference/starlink-ast` pin has moved to a commit holding Starlink/ast PR 118, and `fixtures/plot3d/` is re-mirrored (`planes`, `norm`, `svg_behind` and the new `svg_noerase` references), so the port follows the fixed suffix routing and `Norm` dump; the pin move is its own PR under `PLAN.md` section 8's protocol and is not part of this one.
- Before writing Rust, classify every `astInitPlot3DVtab` entry (CLAUDE.md "Before porting a class") in the `plot3d` module doc, C names in `//` comments: `Grid`, `Text`, `Border`, `Mark` are architecture for stage 3; `PolyCurve`, `BoundingBox`, `GridLine`, `Curve`, `GenCurve`, `Clip`, `SetTickValues` are the refusals, which do not exist on `Plot3D` (spec, "`Draw3d`"); `GrfSet`, `GrfPush`, `GrfPop`, `GetGrfContext`, `ManageLock`, the `Plot3D*` grf callbacks and `Attr3D` are C-ABI or graphics routing, replaced in stage 3 by the private per-face `Grf` adapter; `Transform`, `SetCurrent`, `ClearCurrent`, `RemoveFrame` are architecture ported here; `Equal`, `Cast`, `GetObjSize`, `Clear`, `VSet` and the string `Get/Set/Test/ClearAttrib` are ceremony.
- No drawing and no `Draw3d` in this stage; no change to the `Draw` trait.
- No `frameset_mut()` on `Plot3D` (spec, "`Plot3D`").
- Native output byte for byte with C, including quirks; each quirk mirrored gets a `docs/issues/c-library-quirks.md` entry in the same commit, probed.
- 1-based axes in the Rust API (`norm(1..=3)`, `gap(3)`); C's protected functions take 0-based axes.
- Error messages name the class as C does (`astSetGap(Plot3D): …`): the Plot attribute helpers that hard-code `(Plot)` (`plot/attrs.rs` `attr_axis`) take the class name from the caller.
- `#[doc(alias)]` on each public item mapped from a C header, with its `docs/audits/c-docs/ledger.tsv` row moved from `not-ported` (rows 408–411: `Plot3D`, `RootCorner`, `Norm`, `astPlot3D`).
- `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings`; `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps --all-features`; `CHANGELOG.md` `Unreleased` → `Added`; strip conda variables from the environment for cargo and probes.
- Per-task tests: `cargo test -p starlink-ast --test frames test_plot3d::` (and `--features attribute-strings` for Task 5); full suite once in Task 6.

## Decisions

- **Module:** `crates/starlink-ast/src/plot3d/`: `mod.rs` (`Plot3D`, construction, the FrameSet overrides, vtab classification), `split.rs` (`Fset3D`, `SplitFrameSet`, `StoreAxisInfo`, `SetPlotAttr`, `ChangeRootCorner`, `UpdatePlots`), `attrs.rs` (`Norm`, `RootCorner`, the forwarded Plot attributes), `serial.rs`, `forward.rs` (generated). Public as `starlink_ast::plot3d`; `Draw3d` joins it in stage 3.
- **Construction:** `Plot3D::new(frame: &dyn Frame, graphbox: [f32; 6], basebox: [f64; 6]) -> AstResult<Plot3D>` and `Plot3D::default_frame(graphbox, basebox)` for C's NULL frame, mirroring `Plot::new` and `Plot::default_frame`. Boxes are C's order: lower x, y, z then upper x, y, z.
- **Plot part:** built as C builds it: `Plot::default_frame([0.,0.,1.,1.], [0.,0.,1.,1.])`, then the Frame removals, the 2→3 `PermMap` to a 3D `GRAPHICS` Frame (`Title=Graphical Coordinates`), the 3D `WinMap` from `basebox` to `graphbox`, and the supplied FrameSet added, through `pub(crate)` access to the Plot's FrameSet.
- **State:** `plot: Plot` (the Plot part), `plot_xy`, `plot_xz`, `plot_yz: Plot`, `pix_frame: usize`, `base_plot: i32`, `axis_plot: [[i32; 3]; 2]` and `axis_index: [[i32; 3]; 2]` (C's `axis_plot1/2`, `axis_index1/2`, kept as C's ints because Native writes them), `root_corner: Option<RootCorner>`, `norm: [Option<f64>; 3]`, `gbox: [f64; 6]`.
- **Types:** `RootCorner { x: Limit, y: Limit, z: Limit }` with `Limit::{Lower, Upper}`, parsed from and shown as C's three letters (`"LLL"`, `"ULU"`; `RootCornerInt`, `RootCornerString`); `Plane::{Xy, Xz, Yz}`.
- **FrameSet overrides:** inherent `set_current`, `clear_current`, `set_base`, `add_frame`, `remove_frame` on `Plot3D`, each calling the Plot part's and then doing what C's override does (`UpdatePlots` after `set_current`/`clear_current`; `remove_frame` refuses `pix_frame` with `ErrorCode::Pxfrrm` and shifts it).
- **Forwarding:** extend `tools/gen_plot_forward.py` to also write `crates/starlink-ast/src/plot3d/forward.rs`, forwarding to `self.plot.frameset()`, with `transform`/`transform_into` forwarding too (the FrameSet's) and `snapshot`, `equal`, `as_frameset` and the others in `OWN_FRAME`/`OWN_MAPPING` hand-written as Plot's are; the existing freshness test gains a Plot3D twin.
- **Attributes:** typed accessors with Plot's names, generated by a macro over C's table, each entry `(attribute, which plots)`, `whichplots` as C's `MAKE_ALL` gives it: −1 all three Plots, 0 both Plots touching the axis, 1 only the labelling Plot (`AxisPlot`); per-element styles go through `Element2D`; attributes C does not forward (`Edge`, `DrawTitle`, `TitleGap`, `LabelAt`, `Centre`, `TextGapType`) are set on the Plot part only. Setters and clearers return `AstResult<()>` even where Plot's return `()`, because each brings the inner Plots up to date, as C's `VSet` and `Clear` run `UpdatePlots`. Per-axis getters: the Plot part's value if set, else the labelling Plot's. Each inner Plot is readable and writable through `plane(Plane) -> &Plot` and `plane_mut(Plane) -> &mut Plot`, the typed form of C's `_XY` suffix; `plane_mut` bypasses nothing C's suffix path does not also bypass.
- **Native:** `Plot3D` implements the private `Serializable`; the Plot part writes through Plot's own, then Plot3D's cards in `Dump`'s order, `Norm` with its set flag as the fixed C writes it. The loader validates as `de6e47a3` does: an `AxPl*` naming no Plot, an `AxIn*` beyond the Plot's axes, a `BasePl` out of range, a missing inner Plot, or an inner object that is not a Plot is `ErrorCode::Lderr` with C's ordered messages. Add `AnyObject::Plot3D`, the read registries, the `to_node` dispatch, the Frame and Mapping views, `object_text.rs`, and FitsChan's FrameSet-like match. `("Plot3D", "Plot")` already sits in `native_stream.rs`.
- **Oracles:** (a) the 28 mirrored dumps, `fixtures/plot3d/expected/*.dump`, each the Plot3D `testplot3dlog` built from its `cases.txt` row (`input`, `attr`, `box`, `bbox`; `mm` and the actions do not touch the dump, which is written before the actions), read through `cases.txt` by the test; (b) `tools/oracle_fixtures/plot3d_construct_probe.c` and `plot3d_attrs_probe.c`, each writing `crates/starlink-ast/tests/plot3d_*_oracle/cases.rs` in the style of `plot_native_oracle`, for what the dumps do not show: errors, transforms, inner-Plot attribute values and the string layer's answers; (c) the hardening oracle's seven Plot3D cases, already captured.
- **Tests:** `crates/starlink-ast/tests/test_plot3d.rs`, registered in `crates/starlink-ast/tests/frames/main.rs` beside `test_plot`, its header naming `ast_tester/testplot3d.c` (the checkdump test) and `testplot3dattr.c` (PR 118) as ancestors.

## Review Focus

1. **A FrameSet that cannot be split** into an independent pair of axes plus one, such as a 3D `MatrixMap` that mixes all three: C reports `AST__3DFSET`; the port must report `ErrorCode::ThreeDfset`, not build Plots from a wrong split. Pinned in Task 1.
2. **A cube whose independent pair is not axes 1 and 2** (spectral axis first, then RA and Dec): `BasePl`, the axis bookkeeping and which face labels which axis all change. Pinned in Task 1.
3. **Changing the current Frame**, to another sky system, to a Frame whose axes pair differently, and to the `GRAPHICS` Frame itself: `UpdatePlots` rebuilds each inner Plot's current Frame and re-applies the root corner. Pinned in Task 2.
4. **Removing Frames**: the original base Frame (`ErrorCode::Pxfrrm`), a Frame before it (`pix_frame` shifts), and the current Frame. Pinned in Task 2.
5. **A Plot3D over a Region** (`region_plot`): its side planes hold CmpFrames of Boxes as Frames and as Mappings, and the dump is byte for byte C's. Pinned in Task 4; it is the case stage 0 exists for.

---

### Task 1: The object and its construction

**Files:**
- Create: `crates/starlink-ast/src/plot3d/{mod,split,forward}.rs`; modify `crates/starlink-ast/src/lib.rs` (`pub mod plot3d;`), `crates/starlink-ast/src/plot/mod.rs` (`pub(crate)` FrameSet access for construction), `tools/gen_plot_forward.py`
- Create: `tools/oracle_fixtures/plot3d_construct_probe.c`, `crates/starlink-ast/tests/plot3d_construct_oracle/cases.rs` (generated); modify `tools/oracle_fixtures/probes.tsv`
- Create: `crates/starlink-ast/tests/test_plot3d.rs`; modify `crates/starlink-ast/tests/frames/main.rs`

**Interfaces:**
- Produces `starlink_ast::plot3d::{Plot3D, Plane, RootCorner, Limit}`; `Plot3D` is `Clone + Debug` with `new`, `default_frame`, `plane(Plane) -> &Plot`, `plane_mut(Plane) -> &mut Plot`, `graphics_box() -> [f64; 6]`, `pix_frame() -> usize`, `impl Frame`, `impl Mapping`.
- `pub(crate)` in `split.rs`: `fset_3d(fs: FrameSet) -> AstResult<FrameSet>`; `split_frameset(fs: &FrameSet) -> AstResult<Split>`, `Split` holding the three 2D FrameSets, their `label` and `wcs` pairs and `base_plane`; `Plot3D::store_axis_info`, `set_plot_attr(plot: &mut Plot, plane: Plane, label: [i32; 2])`, `change_root_corner(old, new)`.

- [ ] **Step 1:** Write the vtab classification (Global Constraints) into the `plot3d` module doc.
- [ ] **Step 2: Probe.** `plot3d_construct_probe.c` builds Plot3Ds from: NULL; `astFrame(3)`; a 4-D `astFrame` (`Fset3D`); a 2-D Frame (expect `AST__NAXIN`); `plot3d-test1.ast` with `testplot3d.c`'s boxes (`gbox` −1..1, `bbox` 0.5..155.5, 0.5..107.5, 0.5..1640.5); the spectral cube `wcsconv/inputs/skyspec3d.head`; the cube with axes permuted to (frequency, RA, Dec); a 3D `MatrixMap` mixing all axes (expect `AST__3DFSET`); a Plot3D of a Plot3D; `plot3d/inputs/box3d.ast` (a Region); bad and zero-size boxes (expect `AST__BADBX`). For each it prints `Nframe`, `Base`, `Current`, each Frame's `Domain`, `PixFrm`, `BasePl`, the twelve axis bookkeeping ints, and for each inner Plot its graphics box, `Xrev`/`Yrev`, `Nframe`, current Frame `Domain`, `Class` and `Naxes`, and the attributes `SetPlotAttr` and `ChangeRootCorner` set (`Edge(1)`, `Edge(2)`, `NumLab(1)`, `NumLab(2)`, `TextLab(1)`, `TextLab(2)`, `DrawAxes`, `Border`, and whatever else those two functions touch), plus `astTranN` of 5 graphics points forward and back through the Plot3D. Register it in `probes.tsv`.
- [ ] **Step 3: Failing tests** `plot3d_construction_matches_the_c_library` over the cases; `plot3d_rejects_a_frame_that_is_not_3d` (`ErrorCode::Naxin`); `plot3d_rejects_a_frameset_with_no_independent_axes` (`ErrorCode::ThreeDfset`, Review Focus 1); `plot3d_rejects_a_bad_box` (`ErrorCode::Badbx`, each of the three C messages); `plot3d_transform_does_not_normalise` (a graphics point mapping to RA beyond 2π comes back as the FrameSet gives it, where a `Plot` would normalize it).
- [ ] **Step 4:** Implement `astInitPlot3D_`, `Fset3D`, `CreatePlots`, `SplitFrameSet`, `SetPlotAttr`, `StoreAxisInfo`, `ChangeRootCorner` (at `LLL`), each at C's granularity with C's call order (CLAUDE.md "Match C's construction shape"); regenerate `forward.rs`.
- [ ] **Step 5: Pass; commit** `Add Plot3D, built from a Frame or FrameSet as C's astPlot3D builds it`.

### Task 2: The FrameSet overrides

**Files:**
- Modify: `crates/starlink-ast/src/plot3d/{mod,split}.rs`, `tools/oracle_fixtures/plot3d_construct_probe.c`, its `cases.rs`, `crates/starlink-ast/tests/test_plot3d.rs`

**Interfaces:**
- Produces inherent `set_current(FrameRef)`, `clear_current()`, `set_base(FrameRef)`, `add_frame(FrameRef, Box<dyn Mapping>, DynFrame)`, `remove_frame(FrameRef)` on `Plot3D`, each `-> AstResult<()>`, with `Plot`'s signatures.
- `update_plots()` in `split.rs`, a port of `UpdatePlots`, relying as C does on Frame 2 of each split FrameSet matching Frame 2 of the inner Plot.

- [ ] **Step 1: Probe cases** on the `plot3d-test1.ast` and spectral-cube Plot3Ds: after `astSetCurrent` to each Frame index, after `astClear(Current)`, after adding a Frame (a `SkyFrame` in Galactic through a `UnitMap`) and making it current, after removing a Frame before `PixFrm`, after removing the current Frame, and the error on removing `PixFrm`. Each prints the same state as Task 1.
- [ ] **Step 2: Failing tests** `plot3d_frameset_changes_match_the_c_library` (Review Focus 3, including `set_current(FrameRef::Index(1))`, the `GRAPHICS` Frame); `plot3d_refuses_to_remove_its_pixel_frame` (`ErrorCode::Pxfrrm`); `plot3d_pixel_frame_follows_a_removal` (Review Focus 4).
- [ ] **Step 3: Implement**, `update_plots` reading `root_corner` as C's `astGetRootCorner` does and re-applying it with `change_root_corner(rc, rc)`.
- [ ] **Step 4: Pass; commit** `Keep a Plot3D's inner Plots in step with its current Frame`.

### Task 3: Attributes

**Files:**
- Create: `crates/starlink-ast/src/plot3d/attrs.rs`; modify `crates/starlink-ast/src/plot/attrs.rs`, `crates/starlink-ast/src/plot/elements.rs` (class name in errors)
- Create: `tools/oracle_fixtures/plot3d_attrs_probe.c`, `crates/starlink-ast/tests/plot3d_attrs_oracle/cases.rs`; modify `tools/oracle_fixtures/probes.tsv`
- Modify: `crates/starlink-ast/tests/test_plot3d.rs`, `docs/audits/c-docs/ledger.tsv`, `CHANGELOG.md`

**Interfaces:**
- `norm(axis) -> AstResult<f64>` (unset: 1.0), `set_norm`, `test_norm`, `clear_norm`; `root_corner() -> RootCorner` (unset: `LLL`), `set_root_corner(RootCorner)` (calls `change_root_corner(old, new)`), `test_root_corner`, `clear_root_corner`.
- Every Plot attribute accessor Plot has, by the same name, on `Plot3D`, with per-axis ones accepting axis 3; getters and testers have Plot's signatures, and setters and clearers return `AstResult<()>`, since each brings the inner Plots up to date.

- [ ] **Step 1: Probe.** On the `plot3d-test1.ast` Plot3D and a default one: `Norm` and `RootCorner` unset, set (every one of the eight corners), cleared; each forwarded Plot attribute set on axes 1, 2 and 3 (or on its elements), then read back from the Plot3D and from each inner Plot through `astGet` on the inner Plots obtained with C's internal pointers (`astMakePointer`, `docs/issues/c-oracle-probe-recipe.md`), and cleared; each non-forwarded attribute set and shown absent from the inner Plots; an axis 4 (`AST__AXIIN`). After each `RootCorner`, print every inner Plot's `Edge(1)`, `Edge(2)`, `NumLab`, `TextLab` and the other attributes `ChangeRootCorner` sets.
- [ ] **Step 2: Failing tests**, one per family: `plot3d_norm_and_root_corner_match_the_c_library`, `plot3d_forwards_axis_attributes_as_c_does`, `plot3d_forwards_scalar_attributes_as_c_does`, `plot3d_forwards_element_styles_as_c_does`, `plot3d_keeps_unforwarded_attributes_to_itself`, `plot3d_rejects_axis_4`.
- [ ] **Step 3: Implement**; ledger rows for `RootCorner` and `Norm`; `#[doc(alias)]`.
- [ ] **Step 4: Pass; CHANGELOG; commit** `Add Plot3D's attributes, forwarded to its inner Plots as C forwards them`.

### Task 4: Native save and load

**Files:**
- Create: `crates/starlink-ast/src/plot3d/serial.rs`; modify `crates/starlink-ast/src/serial/{mod,object_text}.rs`, `crates/starlink-ast/src/fitschan/mod.rs`
- Modify: `crates/starlink-ast/tests/test_plot3d.rs`, `crates/starlink-ast/tests/test_hardening_oracle.rs`, `crates/starlink-ast/tests/test_cast.rs`, `crates/starlink-ast/tests/test_verification_ledger.rs`, `PLAN.md`

**Interfaces:**
- `Plot3D` implements the private `Serializable`; `AnyObject::Plot3D(Box<Plot3D>)`; Channel and `from_str`/`to_string` read and write `Begin Plot3D`.
- A test helper `fn oracle_cases() -> Vec<OracleCase>` in `test_plot3d.rs` reading `fixtures/plot3d/cases.txt` (`name | input | attr | box | bbox | mm | actions | camera | erase`, `#` comments) and building each case's Plot3D as `testplot3dlog.c` does: a `.head` input through a FitsChan, anything else as a Native dump, `attr` through `set_attributes`. In this task the dump test covers the thirteen rows whose `attr` is empty (`test1`, `cube`, `setcurrent`, `removeframe`, `bigbox`, `border`, `markers`, `refused`, `outline`, `region_plot`, `svg_ortho`, `svg_persp`, `svg_noerase`) and asserts that count; Task 5 lifts the filter to all 28 rows once the string layer exists. No row is ever skipped silently.

- [ ] **Step 1: Failing tests** `plot3d_dumps_match_the_c_library` (every row of `cases.txt`: build, write with a default `NativeChannel`, equal to `expected/<name>.dump` byte for byte; Review Focus 5 is the `region_plot` row); `plot3d_reads_back_what_c_reads_back` (read each dump, write again, equal to itself: `testplot3dlog`'s checkdump, which C passes for all 28); `plot3d_checkdump` (the port of `testplot3d.c` test 1: `default_frame` with `MinTickLen=0`, write, read, write again, equal); `plot3d_norm_survives_a_dump` (the port of `testplot3dattr.c`'s Norm tests: `Norm(2)=0.5` set, round-tripped, read back set with its value, `Norm(1)` unset; set then cleared leaves no `Norm1` card). In `test_hardening_oracle.rs`, delete the seven `("testloaderhardening", 45..=51)` rows of `HARDENING_EXCLUDED` so the oracle compares them; in `test_cast.rs`, add `check_no_cast("a Plot into a Plot3D", ...)` and `check_cast::<FrameSet>("a Plot3D into a FrameSet", ...)` as `testcast.c` has them, and remove the header's "Plot3D cases are left out" line.
- [ ] **Step 2: Run** `cargo test -p starlink-ast --test frames test_plot3d:: test_cast::` and `--test serial test_hardening_oracle::` — Expected: FAIL (no `Begin Plot3D` reader; the hardening cases load nothing).
- [ ] **Step 3: Implement** `serial.rs` with the loader validation of `de6e47a3` (C's ordered messages, as the hardening oracle records them); remove the expected-unread partition for `plot3d/expected/` from `object_text.rs`'s `every_class_name_matches_the_class_its_dump_names`; any mismatch C's dump forces gets a `c-library-quirks.md` entry.
- [ ] **Step 4: Run** the Step 2 commands — Expected: PASS, the seven hardening cases compared and matching.
- [ ] **Step 5:** `PLAN.md`: `testplot3d.c` test 1 ported (test 2 draws; stage 3), `testplot3dattr.c`'s Norm half ported (the suffix half is Task 5), the `testcast.c` row's Plot3D cases in, the `testloaderhardening.c` row's Plot3D parts in, the `fixtures/plot3d/` row (dumps read; logs and SVGs stage 3 and 4), the ledger's `HARDENING_EXCLUDED` count 8 → 1.
- [ ] **Step 6: Commit** `Save and load a Plot3D byte for byte with C`.

### Task 5: The attribute-string layer

**Files:**
- Create: `crates/starlink-ast/src/attributes/plot3d.rs`; modify `crates/starlink-ast/src/attributes/{mod,public}.rs`
- Modify: `tools/oracle_fixtures/plot3d_attrs_probe.c`, its `cases.rs`, `crates/starlink-ast/tests/test_plot3d.rs`, `crates/starlink-ast/tests/test_corruptinput.rs`

**Interfaces:**
- `Plot3D` implements `crate::attributes::Attributes` under the `attribute-strings` feature, as `Plot` does (`attributes/plot.rs`), parsing as the fixed C's `SetAttrib`, `GetAttrib`, `TestAttrib`, `ClearAttrib`: `Norm(axis)`, `RootCorner`, a plane suffix (`Grid_XY`, `Colour_YZ(Axes)`, either spelling, any case) passed to that inner Plot with the suffix removed, anything else to the Plot part.

- [ ] **Step 1: Probe cases** for `astSet`, `astGet`, `astTest` and `astClear` with each form above, every suffix spelling C accepts (`_XY`, `_YX`, `_XZ`, `_ZX`, `_YZ`, `_ZY`, any case), a suffix on a per-axis attribute (`Gap_XY(1)`), an unusable `RootCorner` (`AST__ATTIN`), and `testcorruptinput.c`'s over-long names (300 `x`s with `(1)`, `(1)=1`, `_xy`, and `colour_xyzxyz…`) with C's error for each of set, get, test and clear. Record which inner Plot each suffix reaches: with PR 118 in the pin, `_XZ` reaches the XZ Plot.
- [ ] **Step 2: Failing tests** `plot3d_attribute_strings_match_the_c_library`, `plot3d_plane_suffixes_reach_the_plots_they_name` (the port of `testplot3dattr.c`'s suffix tests, checked through `plane(Plane::Xz).test_colour(PlotElement::Border)` rather than through a dump), and in `test_corruptinput.rs`'s `attributes` the Plot3D and Plot3D-plane cases, with the header's exception line removed; lift Task 4's `plot3d_dumps_match_the_c_library` to every row of `cases.txt`, asserting 28. Run `cargo test -p starlink-ast --features attribute-strings --test frames test_plot3d::` and `--test serial test_corruptinput::attributes` — Expected: FAIL.
- [ ] **Step 3: Implement.** Run the Step 2 commands — Expected: PASS, all 28 dumps byte for byte.
- [ ] **Step 4:** A get of an unset attribute whose Plot default depends on a drawn grid (`Gap`, `Grid`, `Labelling`, `Edge` and the rest `attributes/plot.rs` computes through a grid) returns an error naming Plot3D drawing as not yet ported, never a 2D grid's value, until stage 3.
- [ ] **Step 5: Pass; commit** `Set and get a Plot3D's attributes as strings, with C's plane suffixes`.

### Task 6: Finish

**Files:**
- Modify: `PLAN.md` (the Plot3D row: stage 1 done; `testcorruptinput.c` and `testplot3dattr.c` rows), `CHANGELOG.md`, `docs/superpowers/specs/2026-11-22-plot3d-design.md` (stage 1 done, with any divergence found)

- [ ] **Step 1:** `cargo test -p starlink-ast --all-features`, `cargo test -p starlink-ast`, `cargo test -p ast-bench`, `cargo test -p ast-plot-demo`: all pass.
- [ ] **Step 2:** `cargo fmt --check`, clippy and doc commands from Global Constraints: clean; `./tools/oracle_fixtures/check_probes_fresh.sh plot3d_construct_probe plot3d_attrs_probe`: `SAME`.
- [ ] **Step 3:** `./tools/oracle_fixtures/check_c_headers_fresh.sh` and the C documentation gates in `test_c_docs_audit.rs`: pass.
- [ ] **Step 4: Commit** `Record Plot3D stage 1 as done`.

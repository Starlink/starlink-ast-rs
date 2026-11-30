# Plot3D Stage 0: A CmpFrame as a Mapping — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `CmpFrame` that is also a `Mapping`, as C's is, so that `FrameSet::mapping` has C's structure through a CmpFrame holding a Region, the Native reader accepts a CmpFrame where a Mapping belongs, the four exclusions that rested on the old refusal close, and the refusal of a plain Frame in a Mapping slot is re-pinned by a C-written dump.

**Architecture:** `CmpFrame` gains a `MappingFlags` field and implements `Mapping` as `FrameSet` does (`crates/starlink-ast/src/frames/frameset.rs:2644`), its transformation the parallel `CmpMap` of its components that C's `cmpframe.c` `Transform` builds, wrapped in a `PermMap` and its inverse when the CmpFrame's axes are permuted. One crate-private rule says what a Frame is as a Mapping (a Region, a CmpFrame or a FrameSet is itself, any other Frame a `UnitMap`, which is what C's `frame.c` `Transform` builds), and `FrameSet::frame_as_mapping`, `CmpFrame`'s transform and its `map_split` all use it. The Native reader's `mapping_from_node_inner` and `MappingToNode` gain a `CmpFrame` arm each. A C probe prints the oracle, `tests/cmpframe_mapping_oracle/cases.rs`, and the test reads it.

**Tech Stack:** Rust 2024, `starlink-ast`; a C probe against the reference `libast` built with `-ffp-contract=off`, registered in `tools/oracle_fixtures/probes.tsv` and checked by `check_probes_fresh.sh`.

**Spec:** [`docs/superpowers/specs/2026-11-22-plot3d-design.md`](../specs/2026-11-22-plot3d-design.md), "A CmpFrame as a Mapping (stage 0)" and the Background section "A CmpFrame as a Mapping"; [`docs/issues/frame-in-a-mapping-slot.md`](../../issues/frame-in-a-mapping-slot.md), the decision this revises.

## Global Constraints

- Branch `u/timj/plot3d-0-cmpframe-mapping`, stacked on `u/timj/plot3d-design`; one PR. It does not wait for the pin move that stage 1 waits for.
- Spec: "`transform_into` is C's `cmpframe.c` `Transform` ... with C's construction order"; a Mapping the port builds has C's structure, not only C's values (CLAUDE.md "Match C's construction shape"; hazard H2). The one substitution is the spec's: "a `UnitMap` of the picked axes" for a plain Frame picked out of a CmpFrame, recorded as a port gap, never for a Region or a CmpFrame.
- Spec: "A plain Frame in a Mapping slot stays refused, by the same decision as before, narrowed to the classes that are not Mappings in the port."
- The shared fixture tree is one tree mirrored from upstream (CLAUDE.md, "Shared fixture tree"); this stage adds no file under `crates/starlink-ast/tests/fixtures/`. The C-written dumps it needs are printed by the probe into `tests/cmpframe_mapping_oracle/cases.rs`, as other probes embed dumps.
- No skip modes: each exclusion that closes is deleted from its list, and each companion test that watched it (`deferred_fixtures_still_fail_to_load`, `round_trip_exclusions_still_fail`, the `EXCLUDED` companions, `frame_in_a_map_slot_is_rejected`) is kept or retargeted, never weakened; `PLAN.md` section 6 and `test_verification_ledger.rs` are updated in the same commit as each list.
- Error messages name C's routine (`astGetMapping(FrameSet)`, `astMapSplit(CmpFrame)`).
- `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings`; `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps --all-features`; `CHANGELOG.md` `Unreleased` → `Added`; strip conda variables for cargo and the probe (`env -u CC -u LDFLAGS -u CFLAGS`).
- Per-task tests: `cargo test -p starlink-ast --test frames test_cmpframe_mapping::` and the named gates; the full suite once in Task 6.

## Decisions

- **Where:** `crates/starlink-ast/src/frames/cmpframe_mapping.rs`, holding `impl Mapping for CmpFrame` and `pub(crate) fn frame_as_component_mapping(frame: &dyn Frame) -> AstResult<DynMapping>`, declared from `frames/mod.rs`; `cmpframe.rs` gains the field `mapping_flags: MappingFlags` (default) and the module-doc paragraph.
- **The rule** (`frame_as_component_mapping`): a Region (`regions::any_as_region(frame.as_any())`) is its own `clone_box()` as a Mapping; a `CmpFrame` (downcast) is `Box::new(cf.clone())`; a `Plot` (downcast) or any other FrameSet (`frame.as_frameset()`) is a clone of itself, which transforms as its Mapping from its base to its current Frame (C's `frameset.c` `Transform`); any other Frame is `UnitMap::new(frame.naxes())`. `FrameSet::frame_as_mapping` becomes: `None` when `is_unit_frame()`, else `Some(frame_as_component_mapping(frame)?)`; the `AST__INTER` branch goes.
- **The transform:** `fn as_cmpmap(&self) -> AstResult<DynMapping>` on `CmpFrame`, crate-private: `CmpMap::new(frame_as_component_mapping(frame1), frame_as_component_mapping(frame2), Composition::Parallel)`; if `perm` is not the identity, `PermMap::new(inperm, outperm, &[])` with `inperm[i] = perm[i]` and `outperm[perm[i]] = i` (C's arrays, as `i64`), then `CmpMap::new(pmap, map, Series)`, the PermMap inverted (`invert()`), then `CmpMap::new(map2, pmap_inverted, Series)`, in that order. `transform` and `transform_into` validate as `FrameSet`'s do, then run `as_cmpmap()?` in the direction asked, as C passes `forward` on to `astTransform`; the direction matters only for a FrameSet component.
- **The other methods,** each as `FrameSet` or `BoxRegion` implements it: `nin` and `nout` are `naxes()`; `is_inverted` false and `invert_orientation` a no-op (`BoxRegion`'s model); `simplified` returns `(Box::new(new), true)` when `simplify_frame()?` gives a CmpFrame (downcast its `DynFrame`), else `(self.clone_box(), false)`; `rate` is `numeric_rate`, C's generic `Rate` (`mapping.c`), since neither `frame.c` nor `cmpframe.c` installs one; `quad_approx` and every other required method that needs the transformation go through `as_cmpmap()?`; `equal` downcasts `other` to `CmpFrame` and uses `Frame::equal`; `is_linear` true (C's `frame.c` `GetIsLinear`); `has_forward` and `has_inverse` true; `do_not_simplify` false (C's Frame override); `id`/`ident` and their set, clear and test delegate to the Frame-side storage, so the two views of one CmpFrame agree; `map_split_zero_based(in_axes)` is C's `frame.c` `MapSplit`: `pick_axes(self, 1-based axes)`'s Frame through `frame_as_component_mapping`, with `in_axes` as the output axes; `mapping_without_regions` is C's `cmpframe.c` `RemoveRegions` (`:7786`): each component that is a Region becomes its Frame (`Region::get_region_frame`, C `astGetRegionFrame`) and a CmpFrame component recurses, `None` when neither changed, else `Some(Box::new(copy))` with the attributes kept; `class_name` is `"CmpFrame"`, `clone_box` boxes a clone, `to_node` is `Serializable`'s.
- **Reader and writer:** `serial/mod.rs` `mapping_from_node_inner` gains `"CmpFrame" => boxed_mapping::<CmpFrame>(node)` beside the Regions, `MappingToNode for dyn Mapping` a `downcast_ref::<CmpFrame>()` arm, and `AnyObject::as_mapping` and `AnyObject::into_mapping` a `CmpFrame` arm each (the transform oracle reaches a loaded fixture's Mapping through `as_mapping`); `apply_mapping_object_items`'s Ident write is harmless since both views share the storage.
- **Containers follow C when a component is a Frame** (ruled 2026-11-29 from the oracle): `CmpMap`, `TranMap`, `SwitchMap`, `RateMap` and `FrameSet` port the check their C `RemoveRegions` make (`cmpmap.c:3540`): a component whose region removal comes back as a Frame (a CmpFrame, a FrameSet or a Region, `astIsAFrame`) becomes a `UnitMap` of its inputs, then the UnitMap rules C applies; a shared crate-private helper names the test. `CmpMap::map_split` ports C's `MapSplit0` (`cmpmap.c:2713`): a series CmpMap is flattened with the port's `map_list_decompose` (C's `astMapList`, which respects `DoNotSimplify`), each component split in turn, and the pieces rebuilt left-associated with `CmpMap::new(result, piece, Series)`, and likewise C's parallel branch; the oracle's `set_attribute` splits show the structure. These are C's algorithms with no counterpart in the port, which the oracle exposed; the full tier-1 suite is their regression net.
- **Not `SpecFluxFrame`:** C's SpecFluxFrame is a CmpFrame and so a Mapping, but it can hold no Region, so it is always a unit Frame, which C's `Span` never stores; the port's `SpecFluxFrame` is its own type and stays a Frame only, which `UNTRANSFORMABLE` keeps recording.
- **Oracle:** `tools/oracle_fixtures/cmpframe_mapping_probe.c`, `plain` recipe, prints `crates/starlink-ast/tests/cmpframe_mapping_oracle/cases.rs` with `pub struct Case { name, frameset: &str (its Native dump), mapping: &str (astGetMapping(base, current) dump), points: &[[f64; 2]], forward: &[[f64; 2]], inverse: &[[f64; 2]], simplified: &str, splits: &[Split { in_axes: &[usize], out_axes: Option<&[usize]>, mapping: Option<&str> }], without_regions: &str }` (every case is 2-D) and `pub const PLAIN_FRAME_IN_MAP_SLOT: &str`, a FrameSet C wrote with `astFrame( 2, "Domain=TOP2" )` as the Mapping of a link. Dumps are written with a default Channel (`Comment` true, `Full` 0), `BAD` for `AST__BAD`. Cases: `frame_box` (a FrameSet whose current Frame is `CmpFrame( Frame(1, Domain=A), Box(1-D, 0 to 1) )`, reached from a 2-D GRID base through a ZoomMap), `box_box` (two Boxes), `box_frame_permuted` (`CmpFrame( Box, Frame )` with `astPermAxes` swapping its axes), `cmp_in_cmp` (a CmpFrame whose second component is `frame_box`'s CmpFrame), `through_node` (the `frame_box` CmpFrame at a middle node, with a further Frame added through a ZoomMap, and the Mapping asked from base to that Frame: C's `Span` includes a non-unit Frame at every node on the path, so the CmpFrame sits between the two edges), `set_attribute` (`frame_box` after `astSetC( fs, "Domain", "CHANGED" )` on the FrameSet: the FrameSet dump after the integrity restore). Points: four per case, inside and outside the Box on each axis, `AST__BAD` on one.
- **Tests:** `crates/starlink-ast/tests/test_cmpframe_mapping.rs`, registered in `crates/starlink-ast/tests/frames/main.rs` beside `test_cmpframe`.

## Review Focus

1. A CmpFrame with permuted axes holding a Region: the PermMap pair wraps the parallel CmpMap in C's order, and the dump shows it (Task 2, `box_frame_permuted`).
2. A path through a CmpFrame's node without ending on it: the CmpFrame is included between the two edges, as C's `Span` includes a non-unit Frame at every node it passes (Task 2, `through_node`).
3. `astMapSplit` picking one axis of a CmpFrame, plain or Region: C returns a plain Frame as the Mapping, the port a `UnitMap`; values equal, the dump is a named exclusion (Task 2, the thirteen single-axis splits in `SPLIT_DUMP_EXCLUDED`); a two-axis split keeps C's structure and compares.
4. A Frame attribute set through a FrameSet whose current Frame is such a CmpFrame, which used to be `AST__INTER`: the FrameSet dump after it equals C's (Task 2, `set_attribute`).
5. A plain Frame in a Mapping slot is still refused, naming the class, and a CmpFrame of two plain Frames there now reads, transforms as the identity and writes back byte for byte (Tasks 3 and 4).

---

### Task 1: The probe and its oracle

**Files:**
- Create: `tools/oracle_fixtures/cmpframe_mapping_probe.c`, `crates/starlink-ast/tests/cmpframe_mapping_oracle/cases.rs` (generated)
- Modify: `tools/oracle_fixtures/probes.tsv`

**Interfaces:**
- Produces `cases.rs` with `Case`, `Split`, `CASES` and `PLAIN_FRAME_IN_MAP_SLOT` as Decisions names them; Tasks 2 to 4 read it.

- [ ] **Step 1: Write the probe** as `plot_tick_values_probe.c`'s header documents its build, with the six cases and the plain-Frame FrameSet of Decisions; `astMapSplit` is tried on `[0]`, `[1]` and `[0, 1]` for each case's `astGetMapping` result, printing `None` where C returns NULL.
- [ ] **Step 2: Build and run** from `reference/starlink-ast/build`, writing `cases.rs`; register the probe in `probes.tsv` (`plain`, `build`, the output path, `-`).
- [ ] **Step 3: Run** `./tools/oracle_fixtures/check_probes_fresh.sh cmpframe_mapping_probe` — Expected: `SAME`. Read `cases.rs` once: `frame_box`'s `mapping` ends in `Begin CmpFrame` as `MapB` of a `CmpMap`, `through_node`'s holds the CmpFrame between the two ZoomMaps, and `PLAIN_FRAME_IN_MAP_SLOT` holds `Begin Frame` after a `Map<n> =` line.
- [ ] **Step 4: Commit** — `Probe how the C library uses a CmpFrame as a Mapping`

### Task 2: `impl Mapping for CmpFrame`

**Files:**
- Create: `crates/starlink-ast/src/frames/cmpframe_mapping.rs`; modify `crates/starlink-ast/src/frames/mod.rs` (the module and the `pub(crate)` rule), `crates/starlink-ast/src/frames/cmpframe.rs` (the field), `crates/starlink-ast/src/frames/frameset.rs` (`frame_as_mapping`)
- Create: `crates/starlink-ast/tests/test_cmpframe_mapping.rs`; modify `crates/starlink-ast/tests/frames/main.rs`

**Interfaces:**
- Produces `impl Mapping for CmpFrame`, `frame_as_component_mapping`, `CmpFrame::as_cmpmap` (crate-private), and `FrameSet::frame_as_mapping` returning `Some` for a non-unit CmpFrame.
- Produces in the test file `const SPLIT_DUMP_EXCLUDED: &[(&str, &[usize], &str)]` naming every single-axis split of every case (thirteen entries), each with the reason "C's astPickAxes on a CmpFrame gives a plain Frame for one axis, Box axis included, which C returns as the Mapping; the port a UnitMap (the design's substitution)", with `excluded_split_dumps_still_differ`. (Ruled 2026-11-29: the oracle shows C picking one axis of a Region component as a plain Frame too, so the substitution covers every single-axis split, not the two the first draft named.)

- [ ] **Step 1: Write the failing tests**, each over `CASES` built from the case's `frameset` dump with `from_native_string`: `frameset_mapping_matches_the_c_library` (the `mapping` dump equals `fs.mapping(Base, Current)` written with a default `NativeChannel`); `cmpframe_transforms_as_the_c_library` (`fs.mapping(...)` forward and inverse on `points` equal `forward` and `inverse`, bit for bit); `simplified_mapping_matches_the_c_library`; `map_split_matches_the_c_library` (out axes and dump per split, the dump skipped for `SPLIT_DUMP_EXCLUDED` entries with `excluded_split_dumps_still_differ` requiring they still differ); `remove_regions_matches_the_c_library`; `a_frame_attribute_set_through_the_frameset_restores_integrity` (`set_attribute`: `fs.set_domain("CHANGED")` through the FrameSet then its dump equals the case's); `a_cmpframe_is_equal_to_itself_as_a_mapping` (`Mapping::equal` on a clone true, false against the `box_box` CmpFrame).
- [ ] **Step 2: Run** `env -u CC -u LDFLAGS -u CFLAGS cargo test -p starlink-ast --test frames test_cmpframe_mapping::` — Expected: FAIL (`AST__INTER` from `mapping`, and no `Mapping` impl).
- [ ] **Step 3: Implement** Decisions' rule, field, `as_cmpmap`, the `Mapping` impl and the `frame_as_mapping` change; C citations in `//` comments only.
- [ ] **Step 4: Run** the Step 2 command and `cargo test -p starlink-ast --test frames test_cmpframe:: test_frameset::` — Expected: PASS.
- [ ] **Step 5: Commit** — `Make a CmpFrame a Mapping, as the C library's is`

### Task 3: A CmpFrame where a Mapping belongs reads and writes

**Files:**
- Modify: `crates/starlink-ast/src/serial/mod.rs` (`mapping_from_node_inner`, `MappingToNode`), `crates/starlink-ast/src/serial/object_text.rs` (the `unread` assertion)
- Modify: `crates/starlink-ast/tests/test_transform_oracle.rs` (`DEFERRED_LOAD`, `UNTRANSFORMABLE`), `crates/starlink-ast/tests/test_serialisation.rs` (`ROUND_TRIP_EXCLUDED`), `crates/starlink-ast/tests/test_fixture_read_warnings_oracle.rs` and `test_fixture_full_dump_oracle.rs` (`EXCLUDED`), `crates/starlink-ast/tests/test_verification_ledger.rs`, `PLAN.md` (section 6 rows)

**Interfaces:**
- Consumes Task 2's impl.
- Produces: `from_native_string` reads `serialisation/frame_in_map_slot.ast`, and `AnyObject::as_mapping` gives every loaded CmpFrame; the transform oracle then compares the two sections of `frame_in_map_slot.ast` and those of the five CmpFrame fixtures that were untransformable (`serialisation/cmpframe.ast`, `serialisation/region_in_cmpframe.ast`, `wcsconv/framesets/specflux-head.ast`, `wcsconv/framesets/timeplot-head.ast`, `wcsconv/inputs/specflux.ast`): the identity for the four without a Region, C's masking for `region_in_cmpframe.ast` forward.

- [ ] **Step 1: Write the failing test** `a_cmpframe_in_a_mapping_slot_round_trips` in `test_cmpframe_mapping.rs`: read `fixtures/serialisation/frame_in_map_slot.ast`, write it with a default `NativeChannel`, equal byte for byte; transform `(1, 3)` forward through it to `(2, 6)` (C's `astTran2` in the probe's ancestor, `frame_in_map_slot_probe.c`).
- [ ] **Step 2: Run** `cargo test -p starlink-ast --test frames test_cmpframe_mapping::a_cmpframe_in_a_mapping_slot_round_trips` — Expected: FAIL (`unknown Mapping class: CmpFrame`).
- [ ] **Step 3: Implement** the reader, writer, `as_mapping` and `into_mapping` arms; change `object_text.rs`'s `assert_eq!(unread, [...])` to `assert!(unread.is_empty(), ...)`.
- [ ] **Step 4: Run** the Step 2 command, then `cargo test -p starlink-ast --test mappings test_transform_oracle::` and `--test serial` — Expected: the new test PASSES; `deferred_fixtures_still_fail_to_load`, `round_trip_exclusions_still_fail` and the two `EXCLUDED` companions FAIL saying the entries now pass, and the untransformable tally reports the five CmpFrame entries as "no longer skipped".
- [ ] **Step 5: Delete the entries**: `DEFERRED_LOAD`'s row (the table stays, empty, with its doc comment saying what it is for), `UNTRANSFORMABLE`'s five CmpFrame rows, `ROUND_TRIP_EXCLUDED`'s `frame_in_map_slot.ast` row, both `EXCLUDED` rows (tables kept, empty); the matching rows of `test_verification_ledger.rs` and `PLAN.md` section 6 (the `UNTRANSFORMABLE` row's counts become 12 sections and 6 fixtures, the `DEFERRED_LOAD` and `EXCLUDED` rows 0, the round-trip row 2).
- [ ] **Step 6: Run** `cargo test -p starlink-ast --test mappings test_transform_oracle::`, `--test serial`, `--test meta test_verification_ledger::` — Expected: PASS, with the transform oracle comparing the twelve newly covered sections.
- [ ] **Step 7: Commit** — `Read and write a CmpFrame where a Mapping belongs, as the C library does`

### Task 4: The plain-Frame refusal, re-pinned

**Files:**
- Modify: `crates/starlink-ast/tests/test_frame_in_map_slot.rs`, `crates/starlink-ast/tests/test_verification_ledger.rs`, `PLAN.md` (the section 6 row and section 9.6)

**Interfaces:**
- `FRAME_IN_MAP_SLOT_DECLINED` names `PLAIN_FRAME_IN_MAP_SLOT` from `cmpframe_mapping_oracle/cases.rs` (the dump text, not a fixture path) with the reason "a plain Frame in a Map<n> slot; a Frame that is not a Region, CmpFrame or FrameSet is not a Mapping in this port — docs/issues/frame-in-a-mapping-slot.md, revised 2026-11-29".

- [ ] **Step 1: Rewrite** `frame_in_a_map_slot_is_rejected` to read the embedded dump, require `frame_class_in_a_map_slot` to find `Frame` (the helper now matches the plain Frame classes, `Frame`, `SkyFrame`, `SpecFrame`, `DSBSpecFrame`, `TimeFrame`, `FluxFrame`, `SpecFluxFrame`, and no longer `CmpFrame`), and require the read to fail naming `Frame`. Add the third control `a_cmpframe_in_a_map_slot_still_reads` over `serialisation/frame_in_map_slot.ast`, with `frame_class_in_a_map_slot`'s old behaviour inlined as its structural check. Update the module doc.
- [ ] **Step 2: Run** `cargo test -p starlink-ast --test frames test_frame_in_map_slot::` — Expected: PASS (the refusal holds for the plain Frame; the three controls read).
- [ ] **Step 3: Update** the ledger row and `PLAN.md`: section 6's `FRAME_IN_MAP_SLOT_DECLINED` row (one entry, the embedded plain-Frame dump), and section 9.6's heading and text ("DECIDED 2026-10-13, revised 2026-11-29: a CmpFrame is a Mapping; a plain Frame is not").
- [ ] **Step 4: Run** `cargo test -p starlink-ast --test meta test_verification_ledger::` — Expected: PASS.
- [ ] **Step 5: Commit** — `Pin the refusal of a plain Frame in a Mapping slot by a C-written dump`

### Task 5: The record of the difference from C

**Files:**
- Modify: `docs/issues/frame-in-a-mapping-slot.md` (Decision), `docs/superpowers/specs/2026-04-20-rust-port-design.md` (revision history, rev 45; the `Region: Frame + Mapping` note), `crates/starlink-ast/src/frames/cmpframe.rs` (module doc), `CHANGELOG.md`, `PLAN.md` (the port-gap row of the `4029b011` sync closed; a new port-gap row for the UnitMap substitution, "exposed by a Plot3D, or any FrameSet's Mapping, split on the axes of a plain Frame inside a CmpFrame that also holds a Region")

- [ ] **Step 1: Write** the Decision revision: dated 2026-11-29, Plot3D over a Region (`fixtures/plot3d/expected/region_plot.dump`) as the use case, `CmpFrame` the one class added, the plain-Frame refusal kept and re-pinned, the UnitMap substitution for a picked plain Frame named as the remaining difference. The spec note: three Frames are also Mappings (`FrameSet`, `Region`, `CmpFrame`); a plain Frame is not, where C's Frames all are. The module doc: the same in two sentences for crate users. `CHANGELOG.md` `Added`: `CmpFrame` implements `Mapping`, with what it transforms as.
- [ ] **Step 2: Run** `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps --all-features` — Expected: clean.
- [ ] **Step 3: Commit** — `Record that a CmpFrame is a Mapping in this port`

### Task 6: Finish

- [ ] **Step 1:** `env -u CC -u LDFLAGS -u CFLAGS cargo test -p starlink-ast --all-features`, `cargo test -p starlink-ast`, `cargo test -p ast-bench`, `cargo test -p ast-plot-demo`: all pass.
- [ ] **Step 2:** `cargo fmt --check`, clippy and the doc command: clean; `./tools/oracle_fixtures/check_probes_fresh.sh cmpframe_mapping_probe`: `SAME`.
- [ ] **Step 3:** `cargo run --release -p ast-bench -- bits --base main`: no transform's bits change (no transform path this stage touches is in the corpus, and the gate says so).
- [ ] **Step 4: Commit** — `Record Plot3D stage 0 as done`

# Upstream sync to `4029b011`, stage 2 (Plot and CmpFrame) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the port match the C library at `4029b011` for the last four commits of the pin range (ForceExterior unset on a new Plot, supplied tick values keeping their count, CmpFrame equality by component), give Regions the one equality seam the design settled, port the new `testplotattr.c` and `testcmpframe.c` checks, regenerate the Plot probes those commits moved, close the `line_contains` exclusion, and record the stage so the sync is complete.

**Architecture:** One commit per upstream fix, C-faithful at C's granularity: `CmpFrame::is_unit_frame` and `CmpFrame::equal` port cmpframe.c's `IsUnitFrame` and `Equal`; every Region's `Frame::equal` delegates to its `Mapping::equal`, so region.c's `Equal` is reached from a CmpFrame, a FrameSet or a Plot exactly as `astEqual` reaches it; `TickMarks`'s MinTick override gains C's `!minticks` guard. The ForceExterior change is a C change the port already had, so its work is removing the two licences and regenerating the five oracles that carried C's old line.

**Tech Stack:** Rust 2024 (`starlink-ast`), C probes in `tools/oracle_fixtures/` against `reference/starlink-ast/build` (at `4029b011`; rebuilt in place, never reconfigured), `check_probes_fresh.sh` (its recipes link on Linux since `d38d8426`).

**Spec:** `docs/superpowers/specs/2026-11-27-upstream-sync-4029b011-design.md` (stage 2 section, "Per-stage method", "Rules settled": one equality for Regions, stage order; "Calls made by Claude": the tick-value fixes are pinned by a probe that loads a 2-D Plot dump carrying tick values).

## Global Constraints

- Branch `u/timj/sync-c-plot`, created from the squashed `u/timj/sync-c-xphmap` (stages 0 and 1, 18 commits over `main`); its first commit `d38d8426` fixed the probe recipes. Never push. Fixups with `git commit --fixup`. Commit messages end with `Generated with AI`, a blank line, `Co-Authored-By: SLAC AI`. The user's untracked `roman-linux.txt` and `docs/perf/2026-10-29-linux-x86_64-native.tsv` are never added.
- Host: SDF, Linux x86_64, bash; `cargo`, `rustc` and the conda env's `cargo-clippy` are on PATH (plain `cargo clippy` fails with a rustc-version mismatch); commit with `SKIP=cargo-clippy,reanchor-citations` when those hooks fail for their known reasons. The `reanchor-citations` hook's real gate is `cargo test -p starlink-ast --test meta test_audit_citations::`; a Rust edit that moves cited lines is followed by `cargo run -q -p audit-tools --bin reanchor-citations -- --rust-only --write docs/audits/mapmerge/<file>.md` for the file it names.
- Probes are regenerated whole with `./tools/oracle_fixtures/check_probes_fresh.sh --write <probe>...` followed by `cargo fmt`, never hand-edited, except Task 5's `line_geometry_oracle`, which the design's platform rule makes a merge: results from a Linux capture, values kept from the macOS capture.
- Rust port of C: match C's construction shape and granularity (CLAUDE.md "Before porting a class"); no margin, bound or special case C lacks. C's `Equal` for CmpFrame compares class, components, axis count, permutation and Domain in that order and returns 0 on the first difference; the port does the same.
- Tests use the public Rust API only (CLAUDE.md "Porting a test"). A new C check lands in the Rust file that already ports its C program, named after what it asserts, with a `///` comment naming the C check. TDD per task: write or change the test, see it fail, port, see it pass. Task 2's new oracle passes before its one-line change too, and says why.
- Docs: one sentence per line, American spelling, no C file or line citations in rendered docs (provenance in `//` comments). A quirk upstream fixed gets its entry retitled `RESOLVED (upstream <hash>): …` with the index link updated, as `78d4c87a`'s and `69f4a702`'s entries were in stages 1 and 0.
- Every exclusion list removed is removed in three places: the test, `test_verification_ledger.rs` and `PLAN.md` §6; `test_verification_ledger::` is run after each.
- Stage end: `cargo test -p starlink-ast --no-fail-fast`, `cargo-clippy --workspace -- -D warnings` and with `--all-targets`, `cargo fmt --check`, `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps`, `./tools/oracle_fixtures/check_probes_fresh.sh plot_native_probe plot_attrs_probe plot_methods_probe attr_strings_probe hardening_probe plot_tick_values_probe line_geometry_probe region_trace_probe`, `cargo test -p starlink-ast --test meta`; results recorded in `PLAN.md` §8.

## Triage

Read from each commit's diff (`git -C reference/starlink-ast show <hash>`) and the Rust site (2026-11-28). Verdicts: **mirror** (port reproduces old C; invert), **missing** (port new C), **matched** (port already does what the new C does), **n/a**.

| commit | verdict | what changes | Rust site | task |
|---|---|---|---|---|
| `162ff48f` | matched | `astInitPlot` sets `forceexterior = -1`, so a new Plot reports ForceExterior unset and dumps no `FrcExt`; `testplotattr.c` asserts it | `plot/attrs.rs` already holds `force_exterior: Option<bool>` starting `None`; the two licences in `test_plot.rs` and five oracles carry C's old line | 1 |
| `b6d01575` | mirror | `TickMarks` lets MinTick replace `nminor` only when no minor tick values were supplied: `if( !minticks && astTestMinTick( this, axis ) )` | `plot/ticks.rs:996`, `if self.test_min_tick(a1)?` | 2 |
| `e640543a` | matched | `DrawTicks` reads `< nmajor` and `< nminor` supplied values, not one more | `plot/axes.rs:510-513` iterates `info.ticks` and `info.minticks` whole; its comment says C reads one past | 2 |
| `c2bb907a` | missing | cmpframe.c gains `Equal`: a unit CmpFrame compares as Frame does; otherwise same class, equal components, same `naxes`, same `perm`, same Domain; `testcmpframe.c` gains `check_region_components_equal` | `frames/cmpframe.rs:1176` `equal` (always `frames_equal`); no `is_unit_frame` override (Frame's default, `true`); `frames/frameset.rs:1227` `frame_as_mapping` expects every non-unit Frame to be a Region | 3, 4 |
| `746873e0` | leftover | stage 1 left the 13 `line_contains` results the fix moved in `LINE_CONTAINS_EXCLUDED`, the probe not building on Linux then | `tests/line_geometry_oracle/cases.rs`, `test_line_geometry.rs` | 5 |
| plot3d.c, grf3d_log.c, `testplot3dlog.c`, `testgrf3dlog.c` commits | n/a | recorded for the Plot3D design; fixtures mirrored unread in stage 0 | — | — |

## Decisions made while planning, for the user's review

1. **The tick-value probe loads a dump C itself wrote.** C's Plot `Dump` writes supplied tick values as `NMjTk<n>`, `MjTk<n>_<i>`, `NMnTk<n>` and `MnTk<n>_<i>` and its loader reads them (plot.c `Dump` and `astLoadPlot`; the port's `plot/serial.rs` mirrors both since `2e3fc593`), so the design's pin stands: the probe builds a Plot, inserts the tick lines before its `End Plot`, reads it back with `astFromString`, and prints `astToString` of the result as the case's dump, so the oracle carries the exact text both libraries load. In the port the one-line change has no observable of its own, since `axes.rs` draws the supplied lists by iterating them; the probe is the first comparison of that path with C and pins the fixed C's output, which the old C could not have given.
2. **`attr_strings_probe` stops getting `ObjSize`.** Its value is the C object's in-memory size, 984 on macOS and 840 on Linux (two `pthread_mutex_t` per object, 24 bytes smaller on Linux, three objects), so an oracle that must print `SAME` on every host cannot hold it, and the Rust test excludes it anyway (`NO_RUST_VALUE_EXCLUDED`: "the Rust library has no in-memory size for an object"). The `TEST`, `SET` and `CLEAR` of `ObjSize` stay; their outcomes are platform-free.
3. **A non-unit Frame that is not a Region, used as a Mapping, is an error.** With `CmpFrame::is_unit_frame` ported, a CmpFrame holding a Region is no longer a unit Frame, and `FrameSet::frame_as_mapping` reaches its `expect`. C returns the Frame itself as the Mapping (frameset.c `GetMapping`, "If not, return the Frame itself"); the port's Frames are not Mappings, so the faithful shape does not exist yet. Task 4 returns `AST__INTER` with a message naming the gap, never a `UnitMap` (CLAUDE.md: prefer an error to a plausible return value), and Task 6 adds the `PLAN.md` §8 row stating what exposes it.
4. **Region `Frame::equal` lives in the `region_frame_attrs!` macro**, delegating to `Mapping::equal`, and the eleven per-class copies go, so there is one seam and no class can drift.
5. **The `line_geometry` oracle is merged, not recaptured**: the 13 booleans from a Linux capture, the values as macOS printed them, per the design's platform rule; on Linux the probe then reports the 14 last-digit values as `DIFFERS`, recorded in its `PLAN.md` row.

## Review Focus

1. A Plot built from a Frame with no attribute set must report ForceExterior, TickAll, Border, Invisible and Clip as unset, read ForceExterior as false, dump no `FrcExt` line, and after a set and a clear read as unset again. Pinned in Task 1 by `a_new_plot_has_no_attribute_set`.
2. A CmpFrame of two plain Frames must still compare by conversion, so two whose components differ only in Title or Label are equal. Pinned in Task 4 by the plain-Frame case of `region_components_compare_by_component` and the existing `test_frame_equality.rs`.
3. Two CmpFrames with the same Region components in the other order, and two whose Region components differ in one bound, must compare unequal. Pinned in Task 4 (cases 22 and 23 of the C check).
4. Two Regions in the same Frame with different bounds must compare unequal as Frames, and a Region compared as a Frame must give the answer it gives as a Mapping. Pinned in Task 3 by `a_region_compares_as_a_frame_as_it_does_as_a_mapping`.
5. A FrameSet holding a CmpFrame with a Region component, asked for the Mapping from that Frame to itself, must return an error rather than panic. Pinned in Task 4 by `a_frameset_cannot_yet_map_through_a_cmpframe_holding_a_region`.
6. A Plot read from a dump carrying supplied tick values, with MinTick set to a different count, must draw exactly the supplied minor ticks, with exterior and with interior labelling, and must re-dump byte for byte. Pinned in Task 2 by `tick_values_match_the_c_library`.

---

### Task 1: ForceExterior is unset on a new Plot (`162ff48f`)

**Files:**
- Modify: `tools/oracle_fixtures/attr_strings_probe.c:140` (the `GET( "ObjSize" )` entry)
- Regenerate: `crates/starlink-ast/tests/{plot_native,plot_attrs,plot_methods,attr_strings,hardening}_oracle/cases.rs`
- Modify: `crates/starlink-ast/tests/test_plot.rs:418-454` (`UNINITIALISED_SET_STATE_EXCLUDED`, `set_state_excluded`, `uninitialised_set_states_still_differ_from_c`), `:462-470` (the `set_state_excluded` use in `plot_attributes_match_the_c_library`), `:607-665` (`UNINITIALISED_FORCE_EXTERIOR_LICENSED`, `licensed_dump`, `uninitialised_force_exterior_still_dumps_as_set_in_c`)
- Modify: `crates/starlink-ast/tests/test_attr_strings.rs:30-45` (`NO_RUST_VALUE_EXCLUDED`, the `Op::Get("ObjSize")` entry)
- Modify: `crates/starlink-ast/tests/test_verification_ledger.rs:304-333`, `PLAN.md:236-238`, `docs/issues/c-library-quirks.md:22,265-272`

**Interfaces:**
- Consumes: `test_plot.rs` helpers `plot_dump(&Plot) -> String` and `attrs::SCENARIOS`; `Plot::new(&dyn Frame, [f32; 4], [f64; 4]) -> AstResult<Plot>`; `BasicFrameBuilder::new(2).domain("PIXEL").build()`; Plot accessors `force_exterior`, `set_force_exterior`, `test_force_exterior`, `clear_force_exterior`, `test_tick_all`, `test_border`, `test_invisible`, `test_clip`.
- Produces: five oracles printing `SAME` on this host; `test_plot.rs` with no ForceExterior licence.

- [ ] **Step 1: Drop the `ObjSize` get from the probe**

In `attr_strings_probe.c:140` delete `GET( "ObjSize" ), ` and leave the `TEST`, `SET` and `CLEAR` entries on the following lines.

- [ ] **Step 2: Regenerate the five oracles**

Run: `./tools/oracle_fixtures/check_probes_fresh.sh --write plot_native_probe plot_attrs_probe plot_methods_probe attr_strings_probe hardening_probe && cargo fmt`
Then: `./tools/oracle_fixtures/check_probes_fresh.sh plot_native_probe plot_attrs_probe plot_methods_probe attr_strings_probe hardening_probe`
Expected: five lines ending `SAME`. `git diff --stat` shows the five `cases.rs` files; their diffs are `FrcExt` lines commented, `("ForceExterior", Some(true), ...)` to `Some(false)`, the `hardening_oracle` pin comment, and the one `ObjSize` get removed.

- [ ] **Step 3: See the licences fail**

Run: `cargo test -p starlink-ast --test frames test_plot:: test_attr_strings::` (two invocations)
Expected: `uninitialised_set_states_still_differ_from_c` fails with "ForceExterior now matches C; remove it", `uninitialised_force_exterior_still_dumps_as_set_in_c` fails with "now dumps ForceExterior as unset; remove the licence", `plot_dumps_match_the_c_library` fails in `licensed_dump`'s `assert_eq!(dump.matches(c_line).count(), 1, ...)`, and `cases_with_no_rust_value_still_differ` fails for the `ObjSize` get it no longer finds.

- [ ] **Step 4: Remove the licences**

In `test_plot.rs` delete `UNINITIALISED_SET_STATE_EXCLUDED`, `set_state_excluded` and `uninitialised_set_states_still_differ_from_c`; in `plot_attributes_match_the_c_library` compare every attribute's set state. Delete `UNINITIALISED_FORCE_EXTERIOR_LICENSED`, `licensed_dump` and `uninitialised_force_exterior_still_dumps_as_set_in_c`; `plot_dumps_match_the_c_library` compares `got` with `case.dump`. In `test_attr_strings.rs` delete the `Op::Get("ObjSize")` entry of `NO_RUST_VALUE_EXCLUDED`.

- [ ] **Step 5: Port `testplotattr.c` as `a_new_plot_has_no_attribute_set` in `test_plot.rs`**

```rust
/// testplotattr.c: a Plot attribute that was never assigned is unset, so it
/// is absent from a Native dump; ForceExterior was the one C left set to 0.
#[test]
fn a_new_plot_has_no_attribute_set() {
    let frame = BasicFrameBuilder::new(2).domain("PIXEL").build().unwrap();
    let mut plot = Plot::new(&frame, [0.0, 0.0, 1.0, 1.0], [0.5, 0.5, 100.5, 100.5]).unwrap();
    assert!(!plot.test_force_exterior());
    assert!(!plot.force_exterior());
    assert!(!plot_dump(&plot).contains("FrcExt"));
    plot.set_force_exterior(true);
    assert!(plot.test_force_exterior() && plot.force_exterior());
    plot.clear_force_exterior();
    assert!(!plot.test_force_exterior());
    assert!(!plot.test_tick_all() && !plot.test_border() && !plot.test_invisible() && !plot.test_clip());
}
```

Adjust only what the accessors' actual signatures require (an `AstResult` on `test_clip`, say), nothing else.

- [ ] **Step 6: Ledger and PLAN**

In `test_verification_ledger.rs` delete the `UNINITIALISED_SET_STATE_EXCLUDED` and `UNINITIALISED_FORCE_EXTERIOR_LICENSED` rows and change `NO_RUST_VALUE_EXCLUDED`'s count from 7 to 6, its text naming "gets of Nobject and RefCount". In `PLAN.md` §6 delete rows 237-238 and make the same count and text change in row 236.

- [ ] **Step 7: Resolve the quirk**

In `docs/issues/c-library-quirks.md` retitle the entry `### RESOLVED (upstream 162ff48f): \`astInitPlot\` never initialised ForceExterior`, update its index line (22) to match (the anchor changes), and rewrite the body in the past tense: C set `forceexterior = -1` at `162ff48f`; the port always started it unset; the two licences in `test_plot.rs` were removed and the five oracles regenerated in this stage. Follow the form of the `RESOLVED (upstream 78d4c87a)` entry.

- [ ] **Step 8: Run the tests**

Run: `cargo test -p starlink-ast --test frames test_plot::`, `... test_attr_strings::`, `cargo test -p starlink-ast --test meta test_verification_ledger::`, and the hardening oracle's test (`rg -l hardening_oracle crates/starlink-ast/tests/*.rs` names the file; its area program is in `tests/*/main.rs`).
Expected: all pass.

- [ ] **Step 9: Commit**

```bash
git add tools/oracle_fixtures/attr_strings_probe.c crates/starlink-ast/tests PLAN.md docs/issues/c-library-quirks.md
git commit -m "Report ForceExterior unset on a new Plot, as the C library now does"
```

### Task 2: Supplied tick values keep their count (`b6d01575`, `e640543a`)

**Files:**
- Create: `tools/oracle_fixtures/plot_tick_values_probe.c` (the `grflog` recipe, as `plot_curve_probe.c`'s header describes; a row in `tools/oracle_fixtures/probes.tsv`: `plot_tick_values_probe	grflog	build	-	-	crates/starlink-ast/tests/plot_tick_values_oracle/cases.rs	-`)
- Create: `crates/starlink-ast/tests/plot_tick_values_oracle/cases.rs` (generated)
- Modify: `crates/starlink-ast/tests/test_plot_draw.rs` (a `#[path]` module `tick_values` and the test)
- Modify: `crates/starlink-ast/src/plot/ticks.rs:996-998`
- Modify: `crates/starlink-ast/src/plot/axes.rs:510-513` (the comment)

**Interfaces:**
- Consumes: `plot_draw_probe.h` (`capture_start`, `capture_end_tuple`, `rstr`, `SVG_DECL`), `astToString`/`astFromString`; in Rust `common::from_native_string`, `test_plot_draw.rs`'s `log_and_svg`, `compare` and `apply_settings`, `Plot::draw_grid(&mut dyn Grf)`; `get_ticks`'s returned `minticks: Vec<f64>` (empty when none were supplied, as C's `minticks` is NULL).
- Produces: `plot_tick_values_oracle::CASES`, each `Case { name: &str, dump: &str, attr: &str, log: &str, svg: Svg }`.

The one-line change has no observable in the port (decision 1), so the oracle test passes before and after it; it is still written first, as the pin the design asks for.

- [ ] **Step 1: Write the probe**

`plot_tick_values_probe.c`: for each case, build `astPlot( astFrame( 2, "Domain=PIXEL" ), gbox, pbox, "" )` with `gbox = {0.1f, 0.1f, 0.9f, 0.9f}` and `pbox = {0.0, 0.0, 10.0, 10.0}`, take `astToString`, insert the case's tick lines (the `NMjTk1`, `MjTk1_<i>`, `NMnTk1`, `MnTk1_<i>` lines in C's `Dump` form, ` NMjTk1 = 3 	# ` and so on, as the Plot's own dump shows the spacing) before the final ` End Plot` line, read the text back with `astFromString`, and print the case with `dump` = `astToString` of the Plot read back, `attr` applied with `astSet` before the grid, and the call log and SVG of `astGrid` captured as `plot_curve_probe.c` captures a case. Three cases on axis 1: `exterior_mintick` (major 2, 5, 8; minor 3.5, 4.0, 6.5; `attr` `MinTick(1)=5`), `interior` (the same values; `attr` `Labelling=interior`), `plain` (the same values; `attr` empty). Header as the other probes': purpose, the C fixes it pins (`b6d01575`, `e640543a`), the compile line in the `grflog` form, and the run line.

- [ ] **Step 2: Generate the oracle and write the test**

Run: `./tools/oracle_fixtures/check_probes_fresh.sh --write plot_tick_values_probe && cargo fmt && ./tools/oracle_fixtures/check_probes_fresh.sh plot_tick_values_probe`
Expected: `WROTE`, then `SAME`; the `exterior_mintick` log holds three minor tick marks per edge on axis 1, not five.

In `test_plot_draw.rs` add the module (`#[rustfmt::skip] #[path = "plot_tick_values_oracle/cases.rs"] mod tick_values;`) and

```rust
/// The grid of a Plot read from a dump carrying supplied tick values, as the
/// C library draws it since b6d01575 and e640543a: MinTick does not change
/// the count of supplied minor ticks, and interior labelling reads exactly
/// the supplied values. The dump read back is written again byte for byte.
#[test]
fn tick_values_match_the_c_library() {
    let mut failures = Vec::new();
    for case in tick_values::CASES {
        let mut plot = match from_native_string(case.dump).unwrap() {
            AnyObject::Plot(plot) => *plot,
            other => panic!("read a {}", other.class_name()),
        };
        assert_eq!(native_dump(&AnyObject::Plot(Box::new(plot.clone()))).unwrap(), case.dump, "{}", case.name);
        apply_settings(&mut plot, case.attr).unwrap();
        let (log, svg) = log_and_svg(&plot, |plot, grf| plot.draw_grid(grf));
        compare(case.name, &log, &svg, case.log, (&case.svg).into(), &mut failures);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
```

Run: `cargo test -p starlink-ast --test frames test_plot_draw::tick_values_match_the_c_library` and `cargo test -p starlink-ast --test meta test_probes_table::`
Expected: both pass (the port already draws the supplied lists whole). A failure here is a port defect on the supplied-tick path and is fixed before Step 3, C-first.

- [ ] **Step 3: Guard the MinTick override**

In `ticks.rs:996` change `if self.test_min_tick(a1)? {` to `if minticks.is_empty() && self.test_min_tick(a1)? {`, with a comment above it: `// C: TickMarks (plot.c, since b6d01575). Supplied minor tick values keep their count, which DrawTicks reads from the list.`

- [ ] **Step 4: Correct the comment on the interior loop**

In `axes.rs:510-512` replace the three comment lines with: `// C reads exactly the supplied values here (plot.c DrawTicks, since e640543a), as the port always did. This path is reached only with explicit ticks, which a 3-D Plot sets.`

- [ ] **Step 5: Run the Plot tests**

Run: `cargo test -p starlink-ast --test frames test_plot:: test_grid:: test_plot_draw::` (three invocations)
Expected: all pass, unchanged.

- [ ] **Step 6: Commit**

```bash
git add tools/oracle_fixtures/plot_tick_values_probe.c tools/oracle_fixtures/probes.tsv crates/starlink-ast/tests/plot_tick_values_oracle crates/starlink-ast/tests/test_plot_draw.rs crates/starlink-ast/src/plot/ticks.rs crates/starlink-ast/src/plot/axes.rs
git commit -m "Keep the count of supplied minor tick values when MinTick is set"
```

### Task 3: One equality for Regions

**Files:**
- Modify: `crates/starlink-ast/src/frames/frame_attrs.rs:1183-1427` (`region_frame_attrs!`, beside its `fn is_unit_frame`)
- Modify: the `impl Frame for …` block of each of `crates/starlink-ast/src/regions/{box_region,circle,cmpregion,ellipse,interval,moc,nullregion,pointlist,polygon,prism,stc}.rs` (delete its `fn equal(&self, other: &dyn Frame) -> bool`)
- Test: `crates/starlink-ast/tests/test_regions.rs`

**Interfaces:**
- Consumes: `Mapping::equal(&self, other: &dyn Mapping) -> bool` of every Region, which starts from `regions::data::region_equal` (region.c `Equal`).
- Produces: `Frame::equal` of every Region equal to its `Mapping::equal`; Task 4's `CmpFrame::equal` relies on it for Region components.

- [ ] **Step 1: Write the failing test in `test_regions.rs`**

```rust
/// region.c `Equal` is the one equality of a Region, reached whether the
/// Region is compared as a Frame or as a Mapping (c2bb907a's CmpFrame
/// `Equal` compares Region components through it).
#[test]
fn a_region_compares_as_a_frame_as_it_does_as_a_mapping() {
    let frame = || BasicFrameBuilder::new(1).domain("PIXEL").build().unwrap();
    let b1 = BoxRegionBuilder::from_bounds(frame(), &[70.0], &[120.0]).unwrap().build().unwrap();
    let b2 = BoxRegionBuilder::from_bounds(frame(), &[70.0], &[120.0]).unwrap().build().unwrap();
    let b3 = BoxRegionBuilder::from_bounds(frame(), &[70.0], &[130.0]).unwrap().build().unwrap();
    assert!(Frame::equal(&b1, &b2));
    assert!(!Frame::equal(&b1, &b3));
    for (a, b) in [(&b1, &b2), (&b1, &b3), (&b2, &b3)] {
        assert_eq!(Frame::equal(a, b), Mapping::equal(a, b));
    }
    assert!(!Frame::equal(&b1, &frame()));
}
```

Use the builder's real `build` name if it differs; keep the three Boxes and the four assertions.

- [ ] **Step 2: See it fail**

Run: `cargo test -p starlink-ast --test regions test_regions::a_region_compares_as_a_frame_as_it_does_as_a_mapping`
Expected: FAIL at `assert!(!Frame::equal(&b1, &b3))` (today a Region compared as a Frame compares only its current Frame).

- [ ] **Step 3: Move the equality into the macro**

In `region_frame_attrs!`, beside `fn is_unit_frame`, add

```rust
// region.c `Equal`: a Region compared as a Frame is the Region compared,
// so a CmpFrame, FrameSet or Plot holding one reaches the same equality
// as astEqual on the Region itself.
fn equal(&self, other: &dyn $crate::frames::Frame) -> bool {
    other
        .as_any()
        .downcast_ref::<Self>()
        .is_some_and(|that| $crate::mappings::Mapping::equal(self, that))
}
```

and delete the `fn equal(&self, other: &dyn Frame) -> bool` from the `impl Frame` block of the eleven Region files (`rg -n 'fn equal\(&self, other: &dyn Frame\)' crates/starlink-ast/src/regions` lists them; none must remain).

- [ ] **Step 4: Run the three area programs that compare Regions**

Run: `cargo test -p starlink-ast --test regions`, `cargo test -p starlink-ast --test frames`, `cargo test -p starlink-ast --test mappings`, `cargo test -p starlink-ast --test meta test_simplify_regression::` (a NormMap holding a Region now compares it whole when the simplifier cancels a pair)
Expected: all pass. A test that fails because it asserted the old current-Frame-only answer is changed to C's answer only if `region_equal`'s rule gives it (same class, equal points, Frames, Mapping, Negated, Closed); otherwise stop and report the case.

- [ ] **Step 5: Re-anchor the audit citations if `moc.rs`'s lines moved**

Run: `cargo test -p starlink-ast --test meta test_audit_citations::`; on failure run `cargo run -q -p audit-tools --bin reanchor-citations -- --rust-only --write docs/audits/mapmerge/region_moc.md` and rerun.

- [ ] **Step 6: Commit**

```bash
git add crates/starlink-ast/src crates/starlink-ast/tests/test_regions.rs docs/audits/mapmerge
git commit -m "Compare a Region as a Frame the way it is compared as a Mapping"
```

### Task 4: CmpFrame compares Region components by component (`c2bb907a`)

**Files:**
- Modify: `crates/starlink-ast/src/frames/cmpframe.rs:1176-1184` (`equal`), plus a new `is_unit_frame` in the same `impl Frame for CmpFrame`
- Modify: `crates/starlink-ast/src/frames/frameset.rs:1205-1235`, `:1826-1829` (`frame_as_mapping`, `frame_mapping`, `compose_path`)
- Test: `crates/starlink-ast/tests/test_cmpframe.rs`

**Interfaces:**
- Consumes: Task 3's Region `Frame::equal`; `find_frame::frames_equal(&dyn Frame, &dyn Frame) -> bool`; `CmpFrame { frame1: DynFrame, frame2: DynFrame, perm: Vec<usize>, .. }`; `Frame::domain(&self) -> &str`; `AnyObject::CmpFrame(CmpFrame)`; `crate::common::{native_dump, from_native_string}`.
- Produces: `CmpFrame::is_unit_frame`; `FrameSet::frame_as_mapping(&self, idx: usize) -> AstResult<Option<DynMapping>>` and `frame_mapping(&self, node: usize) -> AstResult<Option<DynMapping>>`.

- [ ] **Step 1: Write the failing tests in `test_cmpframe.rs`**

Port `check_region_components_equal` (its return codes 19 to 24 become the six assertions, in order):

```rust
/// testcmpframe.c `check_region_components_equal`: CmpFrames with Region
/// components compare equal to one built from the same components, to a
/// copy and to their dump read back, and unequal to one whose Region
/// differs or whose components are swapped; CmpFrames of plain Frames
/// still compare by conversion.
#[test]
fn region_components_compare_by_component() {
    let pixel = || BasicFrameBuilder::new(1).domain("PIXEL").build().unwrap();
    let bx = |lo: f64, hi: f64| BoxRegionBuilder::from_bounds(pixel(), &[lo], &[hi]).unwrap().build().unwrap();
    let (ba, bb, bc) = (bx(70.0, 120.0), bx(750.0, 1200.0), bx(750.0, 1300.0));
    let cmp = |a: &BoxRegion, b: &BoxRegion| CmpFrame::new(Box::new(a.clone()), Box::new(b.clone())).unwrap();
    let (cf1, cf2, cf3) = (cmp(&ba, &bb), cmp(&ba, &bb), cmp(&ba, &bc));
    let copy = cf1.clone();
    let reread = match from_native_string(&native_dump(&AnyObject::CmpFrame(cf1.clone())).unwrap()).unwrap() {
        AnyObject::CmpFrame(f) => f,
        other => panic!("read a {}", other.class_name()),
    };
    assert!(Frame::equal(&cf1, &cf2));
    assert!(Frame::equal(&cf1, &copy));
    assert!(Frame::equal(&cf1, &reread));
    assert!(!Frame::equal(&cf1, &cf3));
    assert!(!Frame::equal(&cf1, &cmp(&bb, &ba)));
    let plain = || CmpFrame::new(Box::new(pixel()), Box::new(pixel())).unwrap();
    assert!(Frame::equal(&plain(), &plain()));
}

/// The C library returns a CmpFrame holding a Region as the Mapping between
/// that Frame and itself; the port's Frames are not Mappings, so it reports
/// the gap instead of guessing a UnitMap.
#[test]
fn a_frameset_cannot_yet_map_through_a_cmpframe_holding_a_region() {
    let pixel = || BasicFrameBuilder::new(1).domain("PIXEL").build().unwrap();
    let bx = BoxRegionBuilder::from_bounds(pixel(), &[70.0], &[120.0]).unwrap().build().unwrap();
    let cf = CmpFrame::new(Box::new(bx), Box::new(pixel())).unwrap();
    let fs = FrameSet::new(Box::new(cf));
    let err = fs.mapping(FrameRef::Base, FrameRef::Current).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inter);
}
```

Use the real names for the Box builder's finisher, `FrameSet::new`, `FrameRef` and `AstError`'s code accessor; keep the assertions.

- [ ] **Step 2: See them fail**

Run: `cargo test -p starlink-ast --test frames test_cmpframe::region_components_compare_by_component test_cmpframe::a_frameset_cannot_yet_map_through`
Expected: the first fails at `assert!(Frame::equal(&cf1, &cf2))` (conversion through a Region is never a UnitMap); the second fails because `mapping` returns `Ok(UnitMap)` today.

- [ ] **Step 3: Port `IsUnitFrame` and `Equal` into `cmpframe.rs`**

In `impl Frame for CmpFrame` add, with a `// cmpframe.c IsUnitFrame` comment, `fn is_unit_frame(&self) -> bool { self.frame1.is_unit_frame() && self.frame2.is_unit_frame() }`, and replace `equal` with cmpframe.c `Equal` at its granularity: if `self.is_unit_frame()` return `frames_equal(self, other)`; else `other` must downcast to `CmpFrame` (a `SpecFluxFrame` is its own type, so the downcast is `astGetClass`'s comparison), then `self.frame1.equal(that.frame1.as_ref()) && self.frame2.equal(that.frame2.as_ref())`, then `self.naxes() == that.naxes()`, then `self.perm == that.perm`, then `self.domain() == that.domain()`. Replace the old comment with one naming the C method and why a unit CmpFrame keeps the conversion test.

- [ ] **Step 4: Make `frame_as_mapping` report a Frame it cannot represent as a Mapping**

Change `frame_as_mapping` to return `AstResult<Option<DynMapping>>`: `Ok(None)` for a unit Frame, `Ok(Some(region.clone_box()))` for a Region, and for any other Frame `Err(AstError::new(ErrorCode::Inter, format!("astGetMapping(FrameSet): a {} that is not equivalent to a UnitMap cannot yet be used as a Mapping.", <class name>)))` with a `//` comment citing frameset.c `GetMapping` ("return the Frame itself") and decision 3. Propagate through `frame_mapping` and the two callers (`mapping` at line 1207, `compose_path` at 1826 and 1829) with `?`.

- [ ] **Step 5: Run the frames and regions programs and the citation gate**

Run: `cargo test -p starlink-ast --test frames`, `cargo test -p starlink-ast --test regions`, `cargo test -p starlink-ast --test meta test_audit_citations::`
Expected: all pass; re-anchor as in Task 3 Step 5 if the gate names a file.

- [ ] **Step 6: Commit**

```bash
git add crates/starlink-ast/src/frames crates/starlink-ast/tests/test_cmpframe.rs docs/audits/mapmerge
git commit -m "Compare CmpFrames with Region components by component"
```

### Task 5: Close the `line_contains` exclusion (`746873e0`)

**Files:**
- Modify: `crates/starlink-ast/tests/line_geometry_oracle/cases.rs` (13 booleans)
- Modify: `crates/starlink-ast/tests/test_line_geometry.rs:76-…` (`LINE_CONTAINS_REASON`, `LINE_CONTAINS_EXCLUDED`, `excluded_line_contains_cases_still_differ`, the filter in `line_contains_matches_the_c_library`)
- Modify: `crates/starlink-ast/tests/test_verification_ledger.rs:256-265`, `PLAN.md:268,449`

**Interfaces:**
- Consumes: `./tools/oracle_fixtures/check_probes_fresh.sh --capture <dir> line_geometry_probe`.
- Produces: an oracle whose 13 `line_contains` results are C's at `4029b011`.

- [ ] **Step 1: Capture and merge**

Run: `./tools/oracle_fixtures/check_probes_fresh.sh --capture /tmp/lg line_geometry_probe`
For each of the 13 entries of `LINE_CONTAINS_EXCLUDED`, change the boolean of the matching `(frame, segment, point, bool)` line in `cases.rs` to the capture's; the entry `("sky", 10, [1.0, -0.5])` occurs twice and both change. Verify the merge:

```bash
python3 - <<'EOF'
import re
t=lambda s:re.findall(r'-?\d+\.\d+(?:e[-+]?\d+)?|-?\d+|\w+',s)
a=t(open('crates/starlink-ast/tests/line_geometry_oracle/cases.rs').read()); b=t(open('/tmp/lg/line_geometry_probe').read())
assert len(a)==len(b)
d=[(x,y) for x,y in zip(a,b) if x!=y]
print(len(d),'tokens differ; all numeric within 4e-16:',all(abs(float(x)-float(y))<=4e-16*max(abs(float(x)),abs(float(y))) for x,y in d))
EOF
```

Expected: `14 tokens differ; all numeric within 4e-16: True`.

- [ ] **Step 2: See the companion fail**

Run: `cargo test -p starlink-ast --test frames test_line_geometry::`
Expected: `excluded_line_contains_cases_still_differ` fails for every entry ("now matches the oracle"); `line_contains_matches_the_c_library` passes.

- [ ] **Step 3: Remove the exclusion**

Delete `LINE_CONTAINS_REASON`, `LINE_CONTAINS_EXCLUDED`, `excluded_line_contains_cases_still_differ` and the exclusion filter in `line_contains_matches_the_c_library`; delete the ledger row; delete `PLAN.md` §6 row 268; in §8 row 449 end the text "Closed: the 13 results were taken from a Linux capture of the probe at `4029b011` and the macOS values kept; on Linux the probe reports the 14 last-digit values as `DIFFERS`" with stage `2`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p starlink-ast --test frames test_line_geometry::`, `cargo test -p starlink-ast --test meta test_verification_ledger::`, `./tools/oracle_fixtures/check_probes_fresh.sh line_geometry_probe`
Expected: both test runs pass; the probe reports `DIFFERS 14 lines` on this host.

- [ ] **Step 5: Commit**

```bash
git add crates/starlink-ast/tests PLAN.md
git commit -m "Take the sky line_contains results from the C library at 4029b011"
```

### Task 6: Record stage 2

**Files:**
- Modify: `PLAN.md` §8 (stage table row 2; the stale-probe table rows 444 and 449; a new row for decision 3; a stage 2 paragraph after stage 1's; the tracker rows for `testplotattr.c` at 690 and `testcmpframe.c` at 635)
- Modify: `CHANGELOG.md` (`Unreleased` → `Fixed` and `Changed`)

- [ ] **Step 1: PLAN.md**

Stage table: `| 2 | Plot and CmpFrame | u/timj/sync-c-plot | done <date> |`. Row 444: the five probes "Regenerated whole after `attr_strings_probe` stopped getting ObjSize (decision 2 of the stage 2 plan); all print SAME. Closed". New row: `| Port gap | FrameSet mapping through a CmpFrame holding a Region | C returns the Frame itself as the Mapping; the port's Frames are not Mappings, so FrameSet::mapping reports AST__INTER. Exposed by a FrameSet whose Frame is a CmpFrame with a Region component asked for a Mapping to or from it; Plot3D's region_plot case is the first known | Plot3D |`. A stage 2 paragraph in the form of stage 1's: the four commits and how each was ported (triage verdicts), the one equality seam, the five regenerated probes, the closed exclusions (`UNINITIALISED_SET_STATE_EXCLUDED`, `UNINITIALISED_FORCE_EXTERIOR_LICENSED`, `LINE_CONTAINS_EXCLUDED`; `NO_RUST_VALUE_EXCLUDED` 7 to 6), the probe recipes fix (`d38d8426`), the new `plot_tick_values_probe`, and the gates' results. Tracker: `testplotattr.c` → `crates/starlink-ast/tests/test_plot.rs | ported <date> (a_new_plot_has_no_attribute_set)`; `testcmpframe.c` row gains "`check_region_components_equal`, added at `4029b011`, ported <date> (`region_components_compare_by_component`)". The "In progress: sync to `4029b011`" heading becomes "Done: sync to `4029b011`" once the gates pass.

- [ ] **Step 2: CHANGELOG.md**

Under `Fixed`: a CmpFrame with a Region component now equals a copy of itself and differs from one whose Region differs, compared component by component as the C library does; a Region compared as a Frame is now compared as the Region it is, not by its current Frame alone. Under `Changed`: a FrameSet asked for the Mapping through a CmpFrame that holds a Region returns an error naming the gap instead of panicking.

- [ ] **Step 3: Run the stage-end gates**

Run every command of the "Stage end" constraint. Expected: tier 1 passes with 0 failures; clippy, fmt and docs clean; the eight probes print `SAME` except `line_geometry_probe` (`DIFFERS 14 lines`, values) and `region_trace_probe` (`DIFFERS 28 lines`, values); `meta` passes. Record the counts in the stage 2 paragraph.

- [ ] **Step 4: Commit**

```bash
git add PLAN.md CHANGELOG.md
git commit -m "Record stage 2 of the 4029b011 sync in PLAN.md"
```

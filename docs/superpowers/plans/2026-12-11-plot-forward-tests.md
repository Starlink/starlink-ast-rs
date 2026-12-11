# Plot and Plot3D forwarding tests Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Call every method in `plot/forward.rs` and `plot3d/forward.rs` and check that a Plot and a Plot3D do what their FrameSet does, with the inner Plots after a Plot3D setter checked against C.

**Architecture:** A public read-only `Plot3D::frameset()`; one new test file holding a table of cases shared by Plot and Plot3D, each run on the plot and on a clone of its FrameSet; a completeness test over both `forward.rs` files; five setter operations added to the existing C comparison of Plot3D FrameSet changes.

**Tech Stack:** Rust integration tests (public API only), the C reference library under `reference/starlink-ast/build`, `cargo-llvm-cov` for the coverage check.

**Spec:** `docs/superpowers/specs/2026-12-11-plot-forward-tests-design.md`

## Global Constraints

- Branch `u/timj/plot-forward-tests`; never push.
- Tests use the public Rust API only; fixtures are read at run time from `crates/starlink-ast/tests/fixtures/` (both fixtures named below are in `DIST_MANIFEST`).
- Every new source file opens with the two-line AURA copyright and `SPDX-License-Identifier: LGPL-3.0-or-later` header.
- No skip mode, no global tolerance; exclusions are named lists with a reason per entry.
- Comments describe the code as it is; one sentence per line in Markdown; American spelling.
- `cargo fmt`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` and the `meta` gates pass.

## Review Focus

- A case whose call fails on both sides passes while testing nothing about the forwarded effect: Task 2 pins, per class, the exact set of methods expected to return an error (`EXPECTED_ERRORS`), so an argument that silently makes a call fail is caught.
- State carried from one case to the next would make results depend on table order: Task 2 runs every case on fresh fixtures.
- Methods whose argument types are not public cannot be called from an integration test and stay uncovered: Task 2 lists them (`NOT_CALLABLE`) with the type that blocks each, and the completeness test rejects a stale entry.
- Feature-gated methods (the `attr_*` methods behind `attribute-strings`): the completeness test reads the source, so their cases carry the same `cfg` as the trait methods; the test programs always build with `attribute-strings`.
- Objects returned by a method compared through `Debug` could differ in field order or include unordered maps: Task 2 compares returned Frames, Mappings and FrameSets as Native text.

---

### Task 1: `Plot3D::frameset()`

**Files:**
- Modify: `crates/starlink-ast/src/plot3d/mod.rs` (beside `pub fn plane`, near line 660)
- Modify: `CHANGELOG.md` (`## [Unreleased]`, `### Added`)
- Test: `crates/starlink-ast/tests/test_plot3d.rs`

**Interfaces:**
- Produces: `pub fn frameset(&self) -> &FrameSet` on `Plot3D`.

- [ ] **Step 1: Write the failing test**

```rust
/// A Plot3D is a FrameSet, as a Plot is: `frameset` gives the one
/// `Frame::as_frameset` gives.
#[test]
fn plot3d_frameset_is_the_frameset_it_is() {
    let p3d = crate::common::plot::plot3d_test1();
    let fs = p3d.frameset();
    assert!(std::ptr::eq(fs, Frame::as_frameset(&p3d).unwrap()));
    assert_eq!(fs.nframe(), Frame::as_frameset(&p3d).unwrap().nframe());
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p starlink-ast --test frames test_plot3d::plot3d_frameset_is_the_frameset_it_is`
Expected: compile error, no method named `frameset` found for `Plot3D`.

- [ ] **Step 3: Implement `pub fn frameset(&self) -> &FrameSet`**

Doc comment `/// The FrameSet this Plot3D is.`, as `Plot::frameset`'s; body returns the Plot part's FrameSet.
No `frameset_mut`.
CHANGELOG line: `` - `starlink-ast`: `Plot3D::frameset`, the FrameSet a Plot3D is, as `Plot::frameset` gives a Plot's. ``

- [ ] **Step 4: Run the test and the documentation gates**

Run: `cargo test -p starlink-ast --test frames test_plot3d::` and `cargo test -p starlink-ast --test meta`
Expected: both pass.

- [ ] **Step 5: Commit**

```bash
git add crates/starlink-ast/src/plot3d/mod.rs CHANGELOG.md crates/starlink-ast/tests/test_plot3d.rs
git commit -m "Give a Plot3D's FrameSet as Plot gives a Plot's"
```

### Task 2: The forwarding test

**Files:**
- Create: `crates/starlink-ast/tests/test_plot_forward.rs`
- Modify: `crates/starlink-ast/tests/frames/main.rs` (add the module, alphabetically)
- Modify: `crates/starlink-ast/tests/common/mod.rs` (gains `impl_method_names`)
- Modify: `crates/starlink-ast/tests/test_plot.rs`, `crates/starlink-ast/tests/test_plot3d.rs` (their private `method_names` copies replaced by the shared one)

**Interfaces:**
- Consumes: `Plot3D::frameset()` (Task 1), `Plot::frameset()`, `crate::common::plot::plot3d_test1()`, `crate::common::plot::fixture_plot`.
- Produces: `pub fn impl_method_names(text: &str, header: &str) -> std::collections::BTreeSet<String>` in `tests/common/mod.rs`, the body of the existing `method_names` moved unchanged.

- [ ] **Step 1: Move `method_names` into `tests/common/mod.rs` as `impl_method_names`; use it from `test_plot.rs` and `test_plot3d.rs`**

Run: `cargo test -p starlink-ast --test frames test_plot` (matches both files)
Expected: pass, unchanged counts.

- [ ] **Step 2: Write the completeness test (fails first)**

In the new file, with an empty `CASES` table and empty lists:

```rust
#[test]
fn every_forwarded_method_has_a_case() {
    // For each of plot/forward.rs ("impl Frame for Plot", "impl Mapping for Plot")
    // and plot3d/forward.rs (the Plot3D headers): every method name read with
    // impl_method_names is in CASES, OWN or NOT_CALLABLE for that class and trait,
    // and every name in those three is in the file (no stale entries).
}
```

Run: `cargo test -p starlink-ast --test frames test_plot_forward::`
Expected: FAIL, listing the missing methods.

- [ ] **Step 3: Write the harness and the comparison test**

- `CASES: &[Case]`, `struct Case { name: &'static str, call: Call }`, `enum Call { Frame(fn(&mut dyn Frame) -> String), Mapping(fn(&mut dyn Mapping) -> String) }`; one entry per forwarded method name, the same table for both classes, arguments valid for a 2-D and a 3-D plot (axes 1 and 2).
  The returned `String` is the call's result: `format!("{:?}", r)` for plain values and errors, Native text (`to_native_string`) for returned Frames, Mappings and FrameSets.
- Fixtures, built fresh for every case: the 2-D Plot `fixture_plot("plot/proj/ait.head", "", "", None)` (current Frame a SkyFrame); the 3-D `plot3d_test1()` (current Frame a CmpFrame holding a SkyFrame).
- `#[test] fn a_plot_does_what_its_frameset_does()` and `#[test] fn a_plot3d_does_what_its_frameset_does()`: for each case, `let mut reference = plot.frameset().clone();` run the call on the plot and on `reference`; collect a failure unless the two strings are equal and `plot.frameset().to_native_string()` equals `reference.to_native_string()` afterwards; also collect each case whose result is an error, and require that set to equal the class's `EXPECTED_ERRORS`; assert the failure list is empty, printing every failure.
- `OWN`: per class, the methods `tools/gen_plot_forward.py` lists in `OWN_FRAME` and `OWN_MAPPING` (and their Plot3D counterparts), each with a one-line reason and its own assertion in `#[test] fn the_methods_a_plot_implements_itself()`: for example `attr_class` gives `"Plot"` / `"Plot3D"`, `as_frameset` gives the `frameset()` pointer, `equal` of a clone is true, `clone_box` is equal to the original.
- `NOT_CALLABLE`: per class, methods whose parameters use a type the crate does not export (for example `apply_axis_overlay`'s `AxisOverlaySource`), each with the blocking type named.

- [ ] **Step 4: Fill `CASES` until the completeness test passes, and run all three tests**

Run: `cargo test -p starlink-ast --test frames test_plot_forward::`
Expected: PASS.
A comparison failure is a finding, not a case to drop: debug it (superpowers:systematic-debugging), and if the port differs from what C's inheritance implies, stop and report it.

- [ ] **Step 5: Check the completeness test catches a missing case**

Comment out one entry of `CASES`, run Step 4's command.
Expected: FAIL naming that method. Restore it.

- [ ] **Step 6: Measure the coverage of the two files**

With rustup's stable toolchain first on `PATH` (Homebrew's `rustc` has no `llvm-tools`):
`cargo llvm-cov clean --workspace && cargo llvm-cov --no-report -p starlink-ast --test frames && cargo llvm-cov report --lcov --output-path target/lcov.info`
Read the `LH`/`LF` of `src/plot/forward.rs` and `src/plot3d/forward.rs`.
Expected: each above 95%, every uncovered line belonging to a `NOT_CALLABLE` method.

- [ ] **Step 7: Commit**

The body gives both files' coverage and names every uncovered line with its reason.

```bash
git add crates/starlink-ast/tests/test_plot_forward.rs crates/starlink-ast/tests/frames/main.rs crates/starlink-ast/tests/common/mod.rs crates/starlink-ast/tests/test_plot.rs crates/starlink-ast/tests/test_plot3d.rs
git commit -m "Test that a Plot and a Plot3D do what their FrameSet does"
```

### Task 3: Setters against C

**Files:**
- Modify: `tools/oracle_fixtures/plot3d_construct_probe.c` (`changes[]`, `apply_op`)
- Modify: `crates/starlink-ast/tests/test_plot3d.rs` (`apply_op`)
- Regenerate: `crates/starlink-ast/tests/plot3d_construct_oracle/cases.rs`

**Interfaces:**
- Consumes: the existing `CHANGE_CASES` harness (`plot3d_frameset_changes_match_the_c_library`).

- [ ] **Step 1: Capture the probe's current output (the baseline)**

Build and run the probe as its header comment says (lines 32–43), against `reference/starlink-ast/build`, writing to the scratchpad.
Expected: byte-identical to the committed `cases.rs`; if not, stop and report (the reference build is stale).

- [ ] **Step 2: Add five operations on `test1`, on both sides**

| op | C | Rust |
|---|---|---|
| `set_label:1:<text>` | `astSetC( p, "Label(1)", text )` | `Frame::set_label(p3d, 1, text)` |
| `clear_label:1` | `astClear( p, "Label(1)" )` | `Frame::clear_label(p3d, 1)` |
| `set_title:<text>` | `astSetC( p, "Title", text )` | `Frame::set_title(p3d, text)` |
| `set_digits:<n>` | `astSetI( p, "Digits", n )` | `Frame::set_digits(p3d, n)` |
| `set_epoch_mjd:<mjd>` | `astSetC( p, "Epoch", "MJD <mjd>" )` | `Frame::set_epoch_mjd(p3d, mjd)` |

`clear_label:1` follows a `set_label:1:...` in the same change (`set_label:1:X;clear_label:1`), so it clears a set value.

- [ ] **Step 3: Rebuild the probe, regenerate `cases.rs`, and diff**

Expected: the diff adds the five change cases and changes nothing else.

- [ ] **Step 4: Run the C comparison**

Run: `cargo test -p starlink-ast --test frames test_plot3d::plot3d_frameset_changes_match_the_c_library`
Expected: PASS.
A difference is a finding: debug it, do not relax the comparison.

- [ ] **Step 5: Commit**

```bash
git add tools/oracle_fixtures/plot3d_construct_probe.c crates/starlink-ast/tests/test_plot3d.rs crates/starlink-ast/tests/plot3d_construct_oracle/cases.rs
git commit -m "Compare a Plot3D's inner Plots after a Frame attribute is set with C's"
```

### Task 4: The whole suite

- [ ] **Step 1: Whole suite, clippy, fmt**

Run: `cargo test -p starlink-ast --no-fail-fast`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo fmt --all -- --check`
Expected: all pass.

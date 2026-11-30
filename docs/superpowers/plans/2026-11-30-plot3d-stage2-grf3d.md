# Plot3D Stage 2: `Grf3d` and `LogGrf3d` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the port the 3-D drawing-backend interface, `Grf3d`, and the logging backend `LogGrf3d` that writes the C library's `grf3d_log.c` call log byte for byte, so that stage 3 can draw a Plot3D and compare its drawing with the 28 reference logs.

**Architecture:** `Grf3d` is a trait in `starlink_ast::grf` beside `Grf`, one method per `grf3d.h` function, with the justification, attribute, primitive and capability enums `Grf` already has. The text measurement every 3-D backend needs (the text-plane axes from the up and normal vectors, and `grf_log.c`'s character model laid along them) is one crate-private module that `LogGrf3d` uses now and the stage 4 scene backend uses later. `LogGrf3d` is the logging half of `grf3d_log.c`: the same line per call, the same number formats, the same attribute defaults, the same error texts, with the scale in millimeters per world unit as a setting; its SVG half (camera, projection, SVG text) is stage 4.

**Tech Stack:** Rust 2024, `starlink-ast` only (no new dependency); the C oracle is `reference/starlink-ast/src/grf3d_log.c` at pin d471b8a1 through a probe built on the reference library.

**Spec:** `docs/superpowers/specs/2026-11-22-plot3d-design.md`, sections "### `Grf3d`", "### `LogGrf3d`", "## Stages" (stage 2), and the Plot design's decisions it inherits (`docs/superpowers/specs/2026-10-30-plot-design.md`: "A Rust-native trait, wrapped for C later", "Single precision", "The trait follows C's granularity").

## Global Constraints

- Branch `u/timj/plot3d`, on top of stage 1 (the user's decision of 2026-11-29: every Plot3D stage on the one branch).
- "`f32` for every coordinate, vector and box; attribute values `f64`; slices for coordinate arrays." (spec, "`Grf3d`").
- "`cap` answers false for every capability, as the C does." (spec, "`LogGrf3d`").
- Text is measured "in the same `float`/`double` mix and operation order" as `grf3d_log.c`'s `TextBox`, "converted to world units by the scale"; `LogGrf3d` and the stage 4 scene backend "share this as one function" (spec, "`LogGrf3d`").
- The call log is byte for byte with C's: `G3DLine n=%d` and every point at `%.3f`, `G3DMark` with its type and normal, `G3DText`, `G3DTxExt` with the four corners and `bl`, `G3DAttr %s=%.4f prim=%s`, `G3DFlush`, `G3DQch ch=%.6f`; numbers through `sprintf_double` as `LogGrf` prints them, never Rust's `{}` formatting of a float.
- No drawing and no `Draw3d`; no change to the `Grf` trait, `LogGrf` or `SvgGrf`; no SVG, camera or projection (stage 4).
- The probe compares like with like: it compiles `grf3d_log.c` into the probe program with `-ffp-contract=off`, as `grf_log_probe.c` compiles `grf_log.c`, and the Rust values are compared bit for bit (`f32::to_bits`), the log text line for line.
- No skip mode: the replay asserts the probe's case count; a case that cannot match goes in a named exclusion list with a per-case reason and a companion test that fails when it starts matching (the list starts empty).
- Every source file we own opens with the AURA copyright line and the SPDX line; no `#[doc(alias)]` on the `Grf3d` methods, as `Grf` has none: the C-docs gate (`test_c_docs_audit.rs`) requires a `ledger.tsv` row for every alias, and the graphics interface has no rows because its C functions carry no documentation headers; rustdoc with no C file or line citations and no internal C names (provenance in `//` comments).
- `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings`; `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps --all-features`; `CHANGELOG.md` `Unreleased` → `Added`; strip the conda variables from the environment for cargo (`env -u CC -u LDFLAGS -u CFLAGS`), keep them for the probe build.
- Per-task tests: `cargo test -p starlink-ast --test frames test_grf3d::`; the full suite once in Task 3.

## Review Focus

Input classes the spec implies but C's own test does not pin, each with the test that covers it (added to the owning task):

1. A text with a multibyte character (`"°"`, two bytes): C's `strlen` counts bytes, so the box is two characters wide; the port must use the byte length, not the character count. Task 2's probe has a `TxExt` of `"a°"` and the replay compares the box bit for bit.
2. `line` or `mark` with coordinate slices of unequal lengths, which C cannot express (one `n`): the port refuses with `AST__GRFER` naming the method and the three lengths, as `check_points` does for `Grf`. Task 2's `line_refuses_unequal_slices`.
3. `line` with no points: C logs `G3DLine n=0` and draws nothing; the port logs the same line rather than refusing. Task 2's probe has a `Line` with empty slices.
4. A text `Size` of zero or negative: C's `ChrHtMM` uses a scale of 1.0, so the character height is 4 mm again. Task 2's probe sets `Size` to 0.0 and to −1.0 before a `Qch` and a `TxExt`.
5. `VJust::Bottom` (C's `M`): the log prints `M` but the box uses `C`, since `grf3d_log.c` knows only `T`, `C` and `B` vertically. Task 2's probe has `TxExt` and `Text` with `ML`, `MC` and `MR`.

## Decisions

- **Where things live.** `Grf3d` and `TextBox3d` go in `crates/starlink-ast/src/grf/mod.rs` beside `Grf` and `TextBox`, re-exported as `starlink_ast::grf::{Grf3d, TextBox3d, LogGrf3d}`. The shared 3-D model is `crates/starlink-ast/src/grf/model3d.rs` (crate-private): the text-plane axes, the character model laid along them, the attribute table and the character height. `LogGrf3d` is `crates/starlink-ast/src/grf/log3d.rs`.
- **`TextBox3d`:** `pub struct TextBox3d { pub x: [f32; 4], pub y: [f32; 4], pub z: [f32; 4], pub baseline: [f32; 3] }`, the corners anticlockwise from the bottom left as seen from the front of the text plane, and `baseline` the left end of the baseline (C's `bl`). `Debug, Clone, Copy, PartialEq`, as `TextBox`.
- **`Grf3d`:**

  ```rust
  pub trait Grf3d {
      fn line(&mut self, x: &[f32], y: &[f32], z: &[f32]) -> AstResult<()>;
      fn mark(&mut self, x: &[f32], y: &[f32], z: &[f32], marker: i32, norm: [f32; 3]) -> AstResult<()>;
      fn text(&mut self, text: &str, reference: [f32; 3], just: Justification, up: [f32; 3], norm: [f32; 3]) -> AstResult<()>;
      fn text_extent(&mut self, text: &str, reference: [f32; 3], just: Justification, up: [f32; 3], norm: [f32; 3]) -> AstResult<TextBox3d>;
      fn char_height(&mut self) -> AstResult<f32>;
      fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64>;
      fn cap(&mut self, cap: GrfCap, value: i32) -> bool;
      fn flush(&mut self) -> AstResult<()> { Ok(()) }
  }
  ```

  `attr` keeps C's contract: the previous value is returned and the new one stored unless it is `None` or `BAD_VALUE`. `flush` has the empty default `Grf::flush` has. No `scales`: `grf3d.h` has none.
- **Justification.** The trait takes the typed `Justification`, so C's `NULL`, empty and one-character justification strings (logged as `??` and `B?`, measured as `C`) cannot reach a backend; the test file's header records this as the one part of `testgrf3dlog.c` the port does not express. `VJust::Bottom` is printed as `M` by `Justification::code` and measured as `C`, which is what C does with `M`.
- **The model (`model3d.rs`).** `pub(crate) fn text_axes(caller: &str, up: [f32; 3], norm: [f32; 3]) -> AstResult<[[f32; 3]; 3]>` giving `[tx, ty, tz]`: `tz` the normalized normal, then `tx = up × tz` and `ty = tz × tx` formed from the unnormalized `tx`, then both normalized, in that order as C does it, with C's two errors (`"{caller}: Zero length normal vector supplied."` and `"{caller}: Zero length up-vector supplied (or the up-vector is parallel to the normal vector)."`, both `ErrorCode::Grfer`) and C's `vectorNorm` test (a modulus of exactly zero fails). `pub(crate) fn chr_ht_mm(text_size: f64) -> f64` (4.0 mm times the size, a size of zero or less counting as 1.0). `pub(crate) fn text_box(caller: &str, text: &str, reference: [f32; 3], just: Justification, up: [f32; 3], norm: [f32; 3], text_size: f64, mm_per_world: f64) -> AstResult<TextBox3d>` with C's `TextBox` arithmetic in its order and its `float`/`double` mix: `chr_ht` as `f64`; `phys_hu`, `phys_hd`, `phys_w` (from the byte length of `text`) and `padded_w` as `f32` from the `f64` products; the center offsets by justification (`B`: `0.5*(hu+hd)`; `T`: `-0.5*(hu-hd)`; `C` and `M`: `0.5*hd`; `L`: `+0.5*padded_w`; `R`: `-0.5*padded_w`); `s = (1.0 / mm_per_world) as f32`; the center and the four corners and the baseline's left end as C writes them. An empty `text` is the caller's business (see `LogGrf3d`). `pub(crate) struct Attr3d` holding `[[f64; 3]; 5]` by attribute and primitive, all 1.0 at construction, with `fn get(&self, attr, prim) -> f64` and `fn set(&mut self, attr, value: Option<f64>, prim) -> (f64, Option<f64>)` (the old value and the value stored, `None` when `value` was `None` or `BAD_VALUE`), mirroring `VirtualPage::attr`.
- **`LogGrf3d<W: Write>`:** `new(out: W) -> Self` (C's `astGrf3DLogInit`: attributes at their defaults, scale 200.0), `set_scale(&mut self, mm_per_world: f64)` and `scale(&self) -> f64` (C's `astGrf3DLogSetScale`; not an attribute, untouched by `new`'s siblings), `finish(self) -> AstResult<W>` as `LogGrf::finish`. Its `Grf3d`: `line` checks the three slices (`check_points3`, a sibling of `check_points` in `grf/mod.rs`, message `"{method}: {} x values were given with {} y values and {} z values."`) and writes `G3DLine n={n}` followed by ` ({x},{y},{z})` per point and a newline; `mark` the same after `G3DMark type={marker} norm=({},{},{}) n={n}`; `text` writes `G3DText "{text}" ref=(…) just={v}{h} up=(…) norm=(…)`; `text_extent` gives an all-zero `TextBox3d` for an empty text without touching the model, otherwise `text_box("astG3DTxExt", …)`, and writes `G3DTxExt "{text}" ref=(…) just={v}{h} box=(…)-(…)-(…)-(…) bl=(…)` (the error path writes nothing, as C returns before the log line); `char_height` is `(chr_ht_mm(size of Text) / mm_per_world) as f32`, logged `G3DQch ch={%.6f}`; `attr` logs `G3DAttr {STYLE|WIDTH|SIZE|FONT|COLOUR}={%.4f} prim={TEXT|LINE|MARK}` only when a value is stored; `cap` is `false`; `flush` writes `G3DFlush` and flushes the writer. Every `%.3f`, `%.4f` and `%.6f` goes through `sprintf_double`.
- **Oracle.** `tools/oracle_fixtures/grf3d_log_probe.c`, built by a new `grf3dlog` recipe in `check_probes_fresh.sh` (the `grflog` recipe with `../src/grf3d_log.c` in place of `../src/grf_log.c` and the three 2-D stub libraries `-last_grf_2.0 -last_grf_3.2 -last_grf_5.6` in place of `-last_grf3d`), registered in `probes.tsv`, writing `crates/starlink-ast/tests/grf3d_log_oracle/cases.rs` in the style of `grf_log_oracle/cases.rs`: a `Call` enum (`Qch`, `TxExt(text, ref, just, up, norm)`, `Text(…)`, `Line(xs, ys, zs)`, `Mark(xs, ys, zs, type, norm)`, `Attr(name, Option<f64>, prim)`, `Cap(name, value)`, `Flush`, `SetScale(f64)`), an `Expected` enum (`Done`, `Value(f32)`, `Box3d(x, y, z, bl)`, `Previous(f64)`, `Cap(bool)`, `Error`), `CALLS` and `LOG`. The log goes to a `tmpfile()` the probe reads back. Every justification the trait can express (`TL TC TR CL CC CR BL BC BR ML MC MR`), the up and normal variants of `testgrf3dlog.c`'s `test_txext` (tilted up, reversed normal, non-unit x normal with z up, an offset reference point), `Size` 2.0, 0.0 and −1.0 before a `Qch` and a `TxExt`, the scale at 100 and back to 200, the zero normal and the parallel up (`Error`), the empty text, the texts `"a°"` and `"say \"hi\""`, a three-point line, an empty line, a two-point mark, every attribute set and queried for every primitive, every capability, and `Flush`.
- **Tests.** `crates/starlink-ast/tests/test_grf3d.rs`, registered in `crates/starlink-ast/tests/frames/main.rs` beside `test_grf`, its header naming `ast_tester/testgrf3dlog.c` as the ancestor and the divergence (the justification strings the trait cannot express; the SVG tests are stage 4). The shared `assert_lines_eq` and the replay helpers follow `test_grf.rs`; if `tests/common` has a lines comparator, use it.
- **Records.** `PLAN.md`: the `testgrf3dlog.c, testplot3dlog.c` tracker row split, `testgrf3dlog.c` → `test_grf3d.rs` with what is ported and what waits for stage 4; the Plot3D row marks stage 2 done; `CHANGELOG.md` `Added`: the `Grf3d` trait, `TextBox3d` and `LogGrf3d`; the spec's status line and Stages list mark stage 2 done. The C-docs ledger has no rows for `grf.h` or `grf3d.h` (they are the application-supplied interface), so none are added and, since the C-docs gate requires a ledger row for every alias, no `#[doc(alias)]` either, as `Grf` has none.

---

### Task 1: `Grf3d`, the shared 3-D text model and `LogGrf3d` against the ported C expectations

**Files:**
- Modify: `crates/starlink-ast/src/grf/mod.rs` (the trait, `TextBox3d`, `check_points3`, the re-exports)
- Create: `crates/starlink-ast/src/grf/model3d.rs`, `crates/starlink-ast/src/grf/log3d.rs`
- Test: `crates/starlink-ast/tests/test_grf3d.rs` (new; register in `crates/starlink-ast/tests/frames/main.rs` beside `test_grf`)

**Interfaces:**
- Consumes: `Justification`, `VJust`, `HJust`, `GrfAttr`, `GrfPrimitive`, `GrfCap`, `check_points`, `io_error` from `grf/mod.rs`; `sprintf_double`; `BAD_VALUE`; `ErrorCode::Grfer`.
- Produces: `pub trait Grf3d` and `pub struct TextBox3d` as the Decisions give them; `pub(crate) fn check_points3(method: &str, x: &[f32], y: &[f32], z: &[f32]) -> AstResult<()>`; in `model3d.rs`: `pub(crate) fn text_axes(caller: &str, up: [f32; 3], norm: [f32; 3]) -> AstResult<[[f32; 3]; 3]>`, `pub(crate) fn chr_ht_mm(text_size: f64) -> f64`, `pub(crate) fn text_box(caller: &str, text: &str, reference: [f32; 3], just: Justification, up: [f32; 3], norm: [f32; 3], text_size: f64, mm_per_world: f64) -> AstResult<TextBox3d>`, `pub(crate) struct Attr3d` with `new()`, `get(attr, prim) -> f64`, `set(attr, value: Option<f64>, prim) -> (f64, Option<f64>)`; `pub struct LogGrf3d<W: Write>` with `new(out: W)`, `set_scale(&mut self, mm_per_world: f64)`, `scale(&self) -> f64`, `finish(self) -> AstResult<W>` and its complete `Grf3d` implementation, as the Decisions give them.

The model is crate-private and is exercised through `LogGrf3d`, the one backend this stage has; Task 2's probe then pins every value bit for bit.

- [ ] **Step 1: Write the failing tests** in `test_grf3d.rs`, ported from `testgrf3dlog.c` `test_txext`, `test_attr_cap_qch` and `test_line_mark_text`, each box value compared within 1e-6 as C's `expect_near` does and each log line compared exactly (the bit-exact comparison is Task 2's probe):

```rust
fn near(got: f32, want: f32, what: &str) { assert!((f64::from(got) - f64::from(want)).abs() <= 1e-6, "{what}: got {got}, want {want}"); }
fn box_near(got: &TextBox3d, want: [[f32; 3]; 5], what: &str) // corners 0..4 then baseline

#[test] fn text_box_bl_puts_the_reference_at_the_left_end_of_the_baseline()
  // LogGrf3d::new(Vec::new()); text_extent("ab", [0,0,0], BL, up=[0,1,0], norm=[0,0,1])
  // == [[0,-0.004,0],[0.028,-0.004,0],[0.028,0.020,0],[0,0.020,0],[0,0,0]]
#[test] fn text_box_cc_and_mc_center_the_box()
  // CC and MC (VJust::Bottom) both == [[-0.014,-0.014,0],[0.014,-0.014,0],[0.014,0.010,0],[-0.014,0.010,0],[-0.014,-0.010,0]]
#[test] fn text_box_tr_tl_br_put_the_reference_at_a_corner()
  // TR == [[-0.028,-0.024,0],[0,-0.024,0],[0,0,0],[-0.028,0,0],[-0.028,-0.020,0]]
  // TL == [[0,-0.024,0],[0.028,-0.024,0],[0.028,0,0],[0,0,0],[0,-0.020,0]]
  // BR == [[-0.028,-0.004,0],[0,-0.004,0],[0,0.020,0],[-0.028,0.020,0],[-0.028,0,0]]
#[test] fn text_box_follows_the_reference_point_and_the_text_plane()
  // ref [1,2,3] BL == [[1,1.996,3],[1.028,1.996,3],[1.028,2.020,3],[1,2.020,3],[1,2,3]]
  // up [0,1,1] (tilted) == the BL box at the origin
  // norm [0,0,-1] == [[0,-0.004,0],[-0.028,-0.004,0],[-0.028,0.020,0],[0,0.020,0],[0,0,0]]
  // norm [5,0,0], up [0,0,2] == [[0,0,-0.004],[0,0.028,-0.004],[0,0.028,0.020],[0,0,0.020],[0,0,0]]
#[test] fn text_size_scales_the_box_and_the_character_height()
  // attr(Size, Some(2.0), Text) returns 1.0; BL box == [[0,-0.008,0],[0.056,-0.008,0],[0.056,0.040,0],[0,0.040,0],[0,0,0]]
  // char_height() near 0.04; attr(Size, Some(0.0), Text) then char_height() near 0.02; Some(-1.0) likewise
#[test] fn scale_sets_the_world_units_per_millimeter()
  // new: char_height() near 0.02; set_scale(100.0): near 0.04 (C's 0.08 is at Size 2, checked in the log test); scale() == 100.0
#[test] fn text_extent_refuses_a_zero_normal_and_a_parallel_up()
  // norm [0,0,0] -> Err Grfer "astG3DTxExt: Zero length normal vector supplied."
  // up == norm == [0,0,1] -> Err Grfer "astG3DTxExt: Zero length up-vector supplied (or the up-vector is parallel to the normal vector)."
#[test] fn empty_text_has_an_all_zero_box() // text_extent("") == all zeros, Ok
#[test] fn attr_keeps_c_s_contract()
  // attr(Colour, Some(3.0), Line) == 1.0; attr(Colour, None, Line) == 3.0; attr(Width, Some(BAD_VALUE), Mark) == 1.0 and leaves it 1.0; every cap false
#[test] fn log_lines_match_testgrf3dlog()
  // ported from test_attr_cap_qch and test_line_mark_text; the log read back through finish() has exactly these lines in order:
  //   "G3DAttr COLOUR=3.0000 prim=LINE", nothing for the query attr(Colour, None, Line), "G3DAttr SIZE=2.0000 prim=TEXT", "G3DQch ch=0.040000",
  //   after set_scale(100.0) "G3DQch ch=0.080000", nothing for cap, "G3DFlush",
  //   "G3DLine n=3 (0.000,0.000,0.000) (1.000,0.500,0.250) (0.500,0.500,0.125)"  for x=[0,1,0.5] y=[0,0.5,0.5] z=[0,0.25,0.125],
  //   "G3DMark type=2 norm=(0.000,0.000,1.000) n=2 (0.000,0.000,0.000) (1.000,0.500,0.250)"  for the first two of those points,
  //   "G3DText \"hi\" ref=(0.100,0.200,0.300) just=CC up=(0.000,1.000,0.000) norm=(0.000,0.000,1.000)",
  //   "G3DTxExt \"ab\" ref=(0.000,0.000,0.000) just=BL box=(0.000,-0.004,0.000)-(0.028,-0.004,0.000)-(0.028,0.020,0.000)-(0.000,0.020,0.000) bl=(0.000,0.000,0.000)",
  //   "G3DTxExt \"\" ref=(0.000,0.000,0.000) just=BL box=(0.000,0.000,0.000)-(0.000,0.000,0.000)-(0.000,0.000,0.000)-(0.000,0.000,0.000) bl=(0.000,0.000,0.000)"
#[test] fn a_failed_text_extent_logs_nothing() // zero normal -> Err, and the log read back is empty
```

- [ ] **Step 2: Run** `cargo test -p starlink-ast --test frames test_grf3d::` — Expected: FAIL to compile (`Grf3d`, `TextBox3d`, `LogGrf3d` unknown).
- [ ] **Step 3: Implement** `Grf3d`, `TextBox3d` and `check_points3` in `grf/mod.rs` (no `#[doc(alias)]`, as `Grf` has none; rustdoc describing each method for a backend author: coordinates in world units, the up vector and normal defining the text plane, the corners' order), `model3d.rs` as the Decisions give it (`//` comments naming `grf3d_log.c`'s `TextAxes`, `TextBox`, `ChrHtMM` as provenance), and `log3d.rs` with the complete `LogGrf3d` as the Decisions give it. `mod.rs` gains `mod model3d; mod log3d; pub use log3d::LogGrf3d;`.
- [ ] **Step 4: Run** the Step 2 command — Expected: PASS (every test above).
- [ ] **Step 5: Run** `cargo fmt`, clippy, the doc build, and `cargo test -p starlink-ast --test meta` (the source-header and test-area gates) — Expected: clean.
- [ ] **Step 6: Commit** `Add the Grf3d backend trait and LogGrf3d, the 3-D call log`.

### Task 2: The C probe and the bit-exact replay

**Files:**
- Create: `tools/oracle_fixtures/grf3d_log_probe.c`, `crates/starlink-ast/tests/grf3d_log_oracle/cases.rs` (generated)
- Modify: `tools/oracle_fixtures/probes.tsv`, `tools/oracle_fixtures/check_probes_fresh.sh` (the `grf3dlog` recipe), `tools/oracle_fixtures/README.md` if it lists the recipes; `crates/starlink-ast/src/grf/log3d.rs` or `model3d.rs` only where the replay shows a value or a line that differs from C
- Test: `crates/starlink-ast/tests/test_grf3d.rs`

**Interfaces:**
- Consumes: Task 1's `LogGrf3d`, `Grf3d`, `TextBox3d`.
- Produces: `grf3d_log_oracle/cases.rs` with `Call`, `Expected`, `CALLS: &[(Call, Expected)]` and `LOG: &str`; the probe; the recipe.

- [ ] **Step 1: Write the probe** `grf3d_log_probe.c` on the model of `grf_log_probe.c` (its header documents the compiler line; the error library linked whole so that `astError` reports through `astPutErr`), driving `grf3d_log.c` through the sequence the Decisions list, logging to a `tmpfile()` it reads back after each call (flush, then read from the last position; `astGrf3DLogClose` may close the file, so read before it), and printing `cases.rs`. Add the `grf3dlog` recipe to `check_probes_fresh.sh`, the `probes.tsv` row (`grf3d_log_probe  grf3dlog  build  -  -  crates/starlink-ast/tests/grf3d_log_oracle/cases.rs  -`, columns as the neighbors have them), build it in `reference/starlink-ast/build` and generate `cases.rs`. Expected: `cases.rs` with one `Expected::Error` for the zero normal and one for the parallel up, `Box3d` values for every `TxExt`, and `LOG` starting with the first call's line.
- [ ] **Step 2: Write the failing tests** in `test_grf3d.rs`:

```rust
#[test] fn log_grf3d_matches_the_c_library()
  // replay every (Call, Expected) through LogGrf3d::new(Vec::new()) as test_grf.rs's replay does:
  //   Qch -> bits(char_height) == bits(value); TxExt -> bits of x, y, z, baseline == Box3d's, or Err Grfer for Error;
  //   Text/Line/Mark/Flush -> Ok; Attr -> returned == Previous; Cap -> == Cap(bool); SetScale -> set_scale
  // then assert_eq!(cases::CALLS.len(), <the count the probe printed>) and assert_lines_eq(log, cases::LOG)
#[test] fn line_refuses_unequal_slices() // line(&[0.0, 1.0], &[0.0], &[0.0, 1.0]) -> Err Grfer "line: 2 x values were given with 1 y values and 2 z values."; same for mark
#[test] fn an_empty_line_logs_n_0() // line(&[], &[], &[]) -> Ok, log "G3DLine n=0\n" (also a probe case)
```

- [ ] **Step 3: Run** `cargo test -p starlink-ast --test frames test_grf3d::` — Expected: FAIL (`cases` module absent until Step 1's file is in place; then any value or line that differs from C).
- [ ] **Step 4: Fix** any difference the replay shows in `log3d.rs` or `model3d.rs` by reading the C, never by relaxing the comparison.
- [ ] **Step 5: Run** the Step 3 command — Expected: PASS; `./tools/oracle_fixtures/check_probes_fresh.sh grf3d_log_probe` — Expected: `SAME`.
- [ ] **Step 6: Run** `cargo fmt`, clippy, the doc build, and `cargo test -p starlink-ast --test meta` (the probes.tsv gate) — Expected: clean.
- [ ] **Step 7: Commit** `Pin LogGrf3d to the C library's 3-D logging backend bit for bit`.

### Task 3: Finish

**Files:**
- Modify: `PLAN.md` (the tracker row for `testgrf3dlog.c`; the Plot3D row), `CHANGELOG.md`, `docs/superpowers/specs/2026-11-22-plot3d-design.md` (status line and Stages: stage 2 done, with any divergence found)

- [ ] **Step 1:** `cargo test -p starlink-ast` (all pass) and `cargo test -p starlink-ast --all-features` (exactly the nine failures that pre-exist on `main` on this host: six `test_polymap_simd`, two `test_nan_input_parity`, `simplify_regression`'s "RefCell already borrowed"); `cargo test -p ast-bench` and `cargo test -p ast-plot-demo` pass.
- [ ] **Step 2:** `cargo fmt --check`, clippy and the doc build clean; `./tools/oracle_fixtures/check_probes_fresh.sh grf3d_log_probe`: `SAME`.
- [ ] **Step 3:** Records as the Decisions give them; the tracker row says `test_attr_cap_qch`, `test_line_mark_text`, `test_txext` ported, `test_short_just` not expressible through the typed `Justification` (recorded in the test header), `test_svg_no_camera`, `test_svg` and `test_close` for stage 4.
- [ ] **Step 4: Commit** `Record Plot3D stage 2 as done`.

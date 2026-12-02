# starlink-ast-rs: Progress Review, October to December 2026

**Reviewed:** 2026-12-01 · **Tree:** `main` @ `53b9f347`
**C reference:** pinned at `51123135` (C master, 2026-11-30; the v9.6.0 release plus 31 commits)
**Previous reviews:** [`2026-10-19-port-progress-report.md`](2026-10-19-port-progress-report.md) at `69c40996`, and [`2026-10-26-spec-goals-status.md`](2026-10-26-spec-goals-status.md) at `e70bdc5e`

This review updates the October one and keeps its structure where the structure still fits.
Every figure was re-measured on the current trees on a Linux x86-64 host (AMD EPYC, 118 cores) on the review date.
Line counts are **code lines** (blanks and comments excluded) from [`data/count_code_lines.py`](data/count_code_lines.py), committed beside this report, with Rust's inline `#[cfg(test)]` modules and test-only files stripped.
That script replaces the `scc` runs of the earlier reviews, so the October column of every table here was re-measured with it on the October trees: it gives 95,253 Rust lines where `scc` gave 96,341 and 181,554 C lines where `scc` gave 181,769, within 1% in each case, and the two columns of each table are therefore like for like.

---

## Contents

1. [Where the port stands](#1-where-the-port-stands)
2. [Timeline since October](#2-timeline-since-october)
3. [What landed](#3-what-landed)
4. [The oracle relationship](#4-the-oracle-relationship)
5. [Performance](#5-performance)
6. [Status against the oracle](#6-status-against-the-oracle)
7. [Status against the design](#7-status-against-the-design)
8. [What remains](#8-what-remains)
9. [The October risks, revisited](#9-the-october-risks-revisited)
10. [New risks](#10-new-risks)
11. [The pattern since October](#11-the-pattern-since-october)

---

## 1. Where the port stands

In October the core library was complete and verified against frozen C output, three product classes and the vendored C libraries were outstanding, and the C ABI had no code.
Since then `Plot` and `Plot3D` have landed with their logging and SVG backends, every projection, PAL and ERFA routine is Rust so that `starlink-ast` compiles no C, the crate has been published, and a six-week sweep of upstream fixes and reader hardening has been absorbed through seven pin moves.
The functional gap is now three text channels, `YamlChan`, `XmlChan` and `StcsChan`, and the two external graphics backends.

The thing the design exists for has still not started.
`starlink-ast-capi/src/lib.rs` is a 19-line doc comment, no `ast.h` exists, and no C program has linked this library.

| Measure | October (`69c40996`) | Now (`53b9f347`) |
|---|---:|---:|
| Commits | 1,736 | **2,469** (733 since October, 77 of them `fixup!`, in 32 pull requests) |
| Active days since the previous review | 31 | 20 |
| `starlink-ast` production code | 95,253 | **131,275** (152,449 with inline tests) |
| C `src/` code, `.c` files | 181,554 (plus 12,732 in headers) | 184,596 (plus 12,776) |
| C code with a Rust counterpart | 127,959 (70%) | **146,473 (79%)** |
| Port vs C, subsystems with a counterpart | 0.73× | **0.81×** |
| C compiled into `starlink-ast` | wcslib, PAL, ERFA | **none** |
| Tests passing | 4,052 | **5,139**, 0 failing, 13 ignored |
| wcsconv round-trip cases | 194, 0 excluded | 194, 0 excluded |
| Simplify fixtures byte-compared | 515 | 518 |
| Transform-oracle sections gated | 2,261 | 2,265 |
| Plot grid cases, call log byte-compared with C | — | 24, plus 146 grid-geometry rows and 28 Plot3D logs |
| C quirks cataloged | 143 (101 resolved upstream) | **282** (120 resolved upstream, 145 open questions, 17 addressed here) |
| Submodule pin | an unmerged C branch tip, 7 behind master | C master |
| Published | not published | `starlink-ast` 0.1.0 on crates.io (2026-10-26) |
| C-ABI symbols exported | 0 | 0 |

Per-subsystem production code, against the C files each replaces:

| Subsystem | Rust | C | Ratio | October |
|---|---:|---:|---:|---:|
| `serial/` + `channel/` | 5,074 | 2,294 | 2.21× | 1.83× |
| `units/` | 2,552 | 2,540 | 1.00× | 0.98× |
| `fitschan/` | 17,988 | 18,428 | 0.98× | 0.95× |
| `plot/` + `plot3d/` + `grf/` | 14,172 | 16,442 | 0.86× | — |
| `mappings/` | 33,809 | 44,847 | 0.75× | 0.74× |
| `frames/` | 20,461 | 27,838 | 0.73× | 0.65× |
| `table/` + `fitstable/` | 1,813 | 2,611 | 0.69× | 0.67× |
| `coords/` | 747 | 1,090 | 0.69× | 0.69× |
| `regions/` | 16,081 | 25,298 | 0.64× | 0.61× |
| `keymap/` | 2,262 | 5,085 | 0.44× | 0.42× |
| `attributes/` | 4,143 | inside the class files above | — | — |
| **Total** | **119,102** | **146,473** | **0.81×** | 0.73× |

The C column for `plot/` is `plot.c`, `plot3d.c`, `grf3d.c` and the logging and null backends; the PGPLOT and PLplot backends (3,100 lines) are not ported and not counted.
`attributes/` is new: it ports C's per-class `SetAttrib` / `GetAttrib` / `TestAttrib` / `ClearAttrib` chain, whose C lines sit inside every class file in the table, so it is counted in the total but has no C column of its own.
`frames/` rose from 0.65× to 0.73× as the hardening sweep added C's loader checks and messages, and the Plot methods (`gap`, `centre`, `abbrev`, `fields`) are Frame methods in C and here.

The three native libraries replaced the vendored C, and are compared with the C files that have a Rust counterpart:

| Library | Rust | C ported | Ratio | Note |
|---|---:|---:|---:|---|
| `wcslib/` | 5,082 | 3,324 | 1.53× | Every projection and TPN; the Rust carries both a per-value entry that keeps wcslib's bits and a vectorized slice kernel for 22 projection directions |
| `erfa/` | 5,405 | 5,062 | 1.07× | 77 of ERFA's 236 source files, the ones the crate reaches |
| `pal/` | 858 | 522 | 1.64× | 25 of PAL's 29 files; the four unported are calendar helpers the crate does not call |

Beyond `starlink-ast`, the workspace holds `ast-bench` (2,683 lines), `audit-tools` (2,097), `ast-plot-demo` (1,181), `ast-plotter-wasm` (977) and `ast-oracle-tests` (608).
`starlink-ast-capi`, `ast-plugins` and `ast-ffi-tests` hold no code.

### Where the test code is

`crates/starlink-ast/tests/` is 216,384 code lines, of which 129,062 are the generated `*_oracle/cases.rs` files, C output transcribed as Rust literals in 153 directories (October: 113.5k, 49.6k and 125).
Another 21,174 lines of unit tests sit inline in `src/`.
The ratio of test code to production code is 1.8 to 1, and most of the growth since October is oracle data for the hardening sweep (261 corrupt dumps with C's codes and messages), the Plot and Plot3D probes, and the attribute-string probe (362 operations).

---

## 2. Timeline since October

| Dates | Commits | Work |
|---|---:|---|
| Oct 19–27 | 286 | **Review follow-ups and publication.** The C-documentation audit: a ledger of 593 C documentation headers, every one reviewed against the Rust docs, with `#[doc(alias)]` on every public item mapped from `ast.h`. `Show` and the Native string of an Object. The user guide: 220 sections of SUN/211 ported into `starlink_ast::guide` with doctests pinned to their output. The repository moved to `Starlink/starlink-ast-rs` (PR 1, Oct 25), the crates were renamed, every file gained its copyright header, and the changelog and release checklist were written. **`starlink-ast` 0.1.0 was published on Oct 26** by a release workflow using crates.io trusted publishing, and the archive is tested in CI. The pin moved to `c6c60753` once `norm-unit` merged. The spec goals report. |
| Oct 27 – Nov 11 | 118 | **Native wcslib, ERFA and PAL** (DM-56839, merged Nov 11 as PRs 5 to 11). C AST's vendored wcslib and ERFA were first updated upstream (Starlink/ast PR 100, the pin moving to `3d3f255f`) so the port had a current baseline. SphMap's `eraC2s` and `eraS2c` were ported and vectorized; every wcslib projection and TPN's polynomial were ported bit for bit and 22 projection directions vectorized, each kept or rejected by measurement; the PAL routines the crate calls and the ERFA beneath them were ported with a differential test each. Then `vendor/` was deleted: the crate compiles no C and needs no C compiler. |
| Nov 19–23 | 95 | **Plot**, in seven stages (PRs 13 to 20): the Frame methods Plot needs, the `Grf` trait with `LogGrf` and `SvgGrf`, the Plot object with every attribute at C's default, the grid, `RegTrace` and `RegSplit`, the drawing methods, and an egui demo window. **Attribute strings**, C's `astSet` syntax over the typed setters behind the `attribute-strings` feature, ported class by class from C's `SetAttrib` chain and byte-checked against C. **The browser FITS plotter** (PRs 21 and 22): the AST web site's plotter page reproduced as one HTML file running the port in WebAssembly, its three outputs compared with the Fortran program behind the original. |
| Nov 26–29 | 176 | **Upstream syncs and hardening** (PRs 24, 25, 27, 28, 29). The pin moved from `3d3f255f` through `fe26cc9b` (the loader hardening sweep, synced in six stages), `4029b011` (Plot, Moc and XphMap fixes), `6691f492` (the v9.6.0 release) and `d471b8a1` (SVG fixes), each sync with a design document. Fuzz targets for the three readers; `hardening_replay`, which runs the fuzz corpus through the C library and compares codes and messages; 101 entries under the changelog's Fixed. The Moc checked against the CDS HEALPix library, on the C test's 97 cases and a sweep of a million random positions and 2,800 Regions. Angus Comrie's PR 24 from CARTA, the first outside contribution. |
| Nov 30 – Dec 1 | 58 | **Plot3D**, stages 0 to 6 (PR 30): a CmpFrame as a Mapping, the Plot3D object with its three inner Plots, the `Grf3d` trait and `LogGrf3d`, drawing, the scene, camera and SVG projection, the egui 3-D mode and the browser plotter's 3-D mode. The sync to `51123135` (PR 31): curves no longer cross gaps in the Mapping, gated by 146 grid-geometry rows. The all-features tests and lints in CI (PR 32), fixing nine tests that had failed only in that configuration. |

---

## 3. What landed

### Plot and Plot3D

The two classes the October review listed first among the absent are done, with the logging and SVG backends in `starlink_ast::grf`, and checked the way the rest of the port is checked: against C's output, byte for byte where the output is text.

- Every grid case of `fixtures/plot/cases.txt` is drawn through `SvgGrf` and its labels compared with the reference SVGs as C's `run_grid_test.cmake` does, and through `LogGrf`, whose call log is compared byte for byte with a capture from the local C build.
- The 146 rows of `fixtures/plot/geometry.txt` are drawn and each grid line judged against the Plot's Mapping, so a curve drawn across a gap in the sky fails whichever side of the port it comes from.
- Plot3D's 28 `testplot3dlog` cases match C's logs byte for byte in 27 (the 28th, `refused`, logs C's error lines for methods the port's type system does not offer), its 36 dumps match through a Channel, and its five fixed-camera SVGs match element for element.
- The attribute-string layer gives C's names, values and errors on Plot, FrameSet, the Frame classes, FitsChan and Plot3D's plane suffixes, pinned by a probe of 362 operations.

Two demonstrations sit on top: `ast-plot-demo`, an egui window that draws any grid case or any FITS header with editable attributes and turns a 3-D grid by dragging; and `ast-plotter-wasm` with `web/plotter/`, one HTML file that opens from the file system and does what the AST web site's CGI plotter does, in the browser.

### Native wcslib, ERFA and PAL

The design's step 6a, the wcslib port, is done, and the spec's non-goal of leaving PAL and ERFA as C was reversed on the way: all three are Rust, each routine bit for bit the C's result, with golden values captured from the C on macOS so the check survives the C's deletion.
The slice entries that run vectorized trigonometry differ from libm in the last bit by design, and each such direction carries a measured ULP bound in the ledger.
The speed-ups are in §5.

### Hardening

The `fe26cc9b` sync brought C's loader hardening sweep, and with it a change of method: three fuzz targets (`native_read`, `fitschan_read_write`, `mocchan_read`) run under `cargo-fuzz`, and `hardening_replay` runs their corpus through the C library so that each finding is settled by what C does.
The results are the 101 Fixed entries under Unreleased, the `hardening_oracle` of 261 corrupt dumps whose codes and messages the port now gives as C does, three named exclusions with reasons, and a regression test that shares the fuzz targets' entry point.
Among the fixes: a FITS header with a few tens of WCS axes that did not finish reading (exponential `CmpMap` size), a ShiftMap of 65536 axes that built a 34 GB matrix, a Prism that recursed until the stack overflowed, and a Region grid of more points than C can hold.

### Published, documented, and kept current

`starlink-ast` 0.1.0 is on crates.io with the user guide in rustdoc, and the release is gated on the whole CI workflow.
The C-documentation audit's ledger has every row reviewed, and `test_c_docs_audit.rs` fails for a public item without its `#[doc(alias)]` or for rendered docs that cite C.
The pin moved seven times in six weeks, each move through the sync protocol in `CLAUDE.md`, with the corpus-freshness, probe-freshness and header-freshness checks run and their results recorded in `PLAN.md` §8.

---

## 4. The oracle relationship

October described a port that had become C's most productive defect source.
That continued, and the C side merged 349 commits in 13 pull requests between the two pins, among them `norm-unit` (PR 95, 62 fixes found by this port), the loader hardening sweep (PR 104), the Plot3D test matrix (PR 112), the v9.6.0 release (PR 113), SVG and Plot fixes (PR 118), the grid-gap fix from CARTA (PR 115) and the grid geometry gate (PR 117).

`docs/issues/c-library-quirks.md` has 282 entries, up from 143:

- **Resolved upstream: 120** (October: 101).
- **Open questions for upstream: 145** (October: 34).
- **Addressed here, not going upstream: 17** (October: 8).

The open section quadrupled, and its character changed.
Many of the new entries record C documentation that disagrees with C's code, found by the documentation audit (`astFindFrame`'s preference among matches, `Top` and `Bottom` on co-latitude axes, `astInterval`'s limits, the `Warnings` attribute), and others are Plot and Plot3D behaviors found while porting them (tick arrays read past their end, a major-tick search that overflows `int`, a failed grid that leaves state on an inner Plot).
Only two of the 145 link to a filed Starlink/ast issue (issue 116, the two Moc search quirks).
The port mirrors each one, so none blocks it, but the backlog of unfiled questions is the largest it has been (§10).

The port also began to receive from outside: CARTA's PR 24 made SlaMap's FK5 to ICRS steps build their rotation matrices once per transform, and CARTA's C-side PR 115 fixed grid lines drawn across gaps in the sky, which the port then ported.

---

## 5. Performance

The benchmark tooling is unchanged since October; what changed is the arithmetic under it.
The last committed record is `docs/perf/2026-10-30-macos-aarch64-bench-post-erfapal.tsv`, at the end of the native-library work on an Apple M1 Ultra: 47 Mappings and FrameSets in both directions, 94 rows, both engines.
Ratios are Rust time over C time from each engine's fastest sample, with the Rust timing from `rust-cols` at small N, which builds its per-axis views inside the timed call as a C caller of `astTranN` would.

**The `bench` set:**

| Points | Geometric mean | Cases faster than C (of 94) | Cases over 1.1× | October (of 72) |
|---:|---:|---:|---:|---|
| 1 | 0.15 | 94 | 0 | 0.14, 72, 0 |
| 100 | 0.40 | 89 | 1 | 0.36, 70, 1 |
| 1,000,000 | **0.79** | 55 | 17 | 0.84, 38, 14 |

**Real-world FrameSets at a million points:**

| FrameSet | Forward | Inverse | October forward / inverse |
|---|---:|---:|---|
| `lsst` (Rubin) | **0.39** | **0.40** | 0.39 / 0.44 |
| `lsst2` | 0.60 | 0.65 | 0.62 / 0.68 |
| `jan` | 0.92 | **0.51** | 0.92 / 0.93 |
| ACSIS cube | 0.96 | **0.51** | 0.95 / 0.94 |
| `timj` | 0.84 | **0.61** | 0.97 / 0.98 |
| `dss` | 1.01 | 0.89 | 0.95 / 1.00 |

The inverse transforms of `jan`, the ACSIS cube and `timj` halved against C because their SlaMap and SphMap stages now run on the vectorized kernels.
Rubin's `lsst` FrameSet, the stated condition for switching to the port, is 2.5× faster than C in both directions.

**Where the port is still slower at a million points,** all loops of a few nanoseconds per point:

| Case | Ratio | Why |
|---|---:|---|
| MathMap, linear 2-D | 1.8–1.9× | The expression evaluator; not profiled since October |
| TimeMap MJD to Besselian epoch | 1.6× | 2.6 against 1.6 ns per point |
| UnitMap, PermMap | 1.5× | Under 0.6 ns per point; memory bound |
| SpecMap, wavenumber to frequency | 1.45× | Follows code layout, not code; licensed at 25% in `SLOWDOWN_LICENSED` |
| LutMap forward, WinMap | 1.25–1.3× | |
| WcsMap HPX, QSC and CEA inverses | 1.1–1.2× | Measured and left on the scalar loop; the vectorized versions were slower on these |

**The Roman benchmark** (Starlink/ast PR 51's transforms, `ast-bench roman`) at the same commit: SphMap 3.3× C forward and 1.5× inverse, the degree-5 PolyMap 5.1×, the full 2×2 MatrixMap 3.5×, the diagonal MatrixMap at parity.
On Linux x86-64 (`2026-10-29-linux-x86_64-native-wcsmap.tsv`), where the slice loops run in an AVX2 and FMA build chosen at run time, TAN forward is 2.3× C and `lsst` forward 2.4×.

**Since that record** Plot, Plot3D, the hardening sweep and five pin moves have landed, and no record was taken.
For this review `ast-bench bits --base 10f61689` (the merge of the native-library work, the tree the last record describes) was run on this host.
It reports 28 differing entries in 12 fixtures, every one a behavior change the changelog records: a CmpFrame in a Mapping slot now transforms (the Plot3D stage 0 decision, 12 entries), the XphMap boundary fix of `4029b011` (11), the DssMap plate-edge fix (4) and the zero-CDELT pixel size (4).
No other transform's output bits moved.
`ast-bench compare --set bench --base 10f61689`, run on the same host (load average 10 to 12 from other users' work; the harness times both builds in three alternating rounds so they see the same machine), flags one regression.
The two compound-Mapping cases, `cmpmap_parallel` and `cmpmap_series`, are 12 to 20% slower than the same Rust build at `10f61689` at 1, 10 and 100 points in both directions (one point forward: 187 to 213 ns; inverse: 186 to 218 ns) and unchanged at a million points.
This is Rust against its own earlier tree; C was not timed in this run.
Against C the port is still far ahead on these cases: the October record has C at 1,160 to 1,400 ns for the same one-point calls, about 12 times the port's time even after the slowdown, because C creates and deletes two PointSet objects per component Mapping.
The slowdown is about 30 ns more set-up per `CmpMap` call, not per point, so it is invisible at large N, but it is a regression against the gate's 10% threshold and has not been bisected.
The candidates are the `CmpMap` changes of the hardening sync: the linear-time input and output counts, the removal of Regions from a Frame component, and the `Ident` check in `map_split`.
No other case in the set moved beyond the threshold in either direction.

The hot-path constraint holds: `SkyFrame::set_epoch_mjd` and `set_sky_ref_is` are single field assignments.

---

## 6. Status against the oracle

| Tier | What it is meant to prove | State now | October |
|---|---|---|---|
| 1 · Idiomatic Rust | The public API behaves. | **5,139 passing** across the workspace: 5,019 in `starlink-ast` (9 test programs, 4 minutes on this host), 56 in `ast-bench`, 47 in `ast-plot-demo`, 17 in `ast-plotter-wasm`; 5,038 with every feature on. 0 failing. 13 ignored, none skipping an assertion: two golden-value tests that run only on macOS (§10), the 45 GB `testhuge`, three Moc sweeps and a Moc timing, the LSST timing, the investigative oracle report, two probe-output writers, the archive's manifest check, and the macOS-only companion of the grid-geometry exclusion. | 4,052 |
| 2 · Byte-exact regression | Output byte-identical to C on a real corpus. | 518 simplify fixtures; 194 wcsconv cases; 2,265 transform-oracle sections; 823 round-trip dumps; 24 grid call logs and 146 geometry rows; 28 Plot3D logs, 36 dumps and 5 SVGs; 261 hardening dumps; 97 Moc cases against an independent library. All exclusion lists are named, counted in the ledger, and have a companion test that fails when an entry starts passing. | Green, 4 harnesses |
| 3 · C tests vs Rust libast | `ast_tester` programs link the Rust library. | **Not started**: `starlink-ast-capi` exports nothing. | Not started |
| 4 · Live C comparison | Rust and C in one binary, compared. | **Partly started**, as in October: `call_count_parity` loads the C library live and compares call counts per section; `hardening_replay` runs the fuzz corpus through C; `ast-bench roman` and `bits` compare output bits live. No value-by-value suite, and none in CI. | Partly started |
| 5 · Performance gate | Fail on a regression. | `ast-bench compare` and `bits`, run by hand; run for this review (§5). | By hand |

### The relaxations

The ledger in `PLAN.md` §6, mirrored by `test_verification_ledger.rs`, has grown from about 45 rows to about 80, almost all of them new gates rather than new relaxations.
The ones that matter for a parity claim:

- **wcsconv and simplify:** unchanged since October: 12 wcsconv cases within `astEQUAL` against x86-64 captures, 2 dropping `IsSimp` lines; 158 negative simplify fixtures stripping `IsSimp`, 4 platform-drift values, 9 `IsSimp` or `Invert` cards that record C's shared-object history, 2 within `astEQUAL`, 3 under-tagged by one abandoned-probe card.
- **The vectorized kernels:** each slice direction that runs them carries a measured bound against the per-value entry that keeps C's bits (TAN forward 18 ULP, ZPN 5, the zenithals, conics, Bonne and quad-cubes each their own), and 306 of 1,584 sky conversions that pass through SlaMap's FK4/FK5 kernels compare with C within 1.33e-15 radian instead of bit for bit.
  These are the price of the §5 speed-ups and are the one class of relaxation that grew.
- **Plot:** 2 grid-label cases C's own harness also skips; 6 grid-geometry rows gated on Linux only (§10); 9 TimeFrame `centre` cases that differ from C by decision; 9 date-axis gaps compared within 8 ULP of the current time; 3 text widths C measures in bytes.
- **Plot3D:** 1 log, 1 draw case, 1 construction prefix and 1 string dump, each a C behavior the port's types rule out, with the rest of each case still compared.
- **Hardening:** 3 of 261 dumps (a top-level PointSet the port refuses by decision, and two whose error order differs).
- **Smaller oracles:** about 30 entries across cursor, object-ID, map-split, attribute-string, FITS plotter and CmpFrame-split tests, each with a reason and a companion test.

No harness has a skip mode.

---

## 7. Status against the design

### Goals

| Goal | October | Now |
|---|---|---|
| 1 · Idiomatic Rust API | Met | Met; the spec is at rev 46, the one new decision being that a `CmpFrame` is a `Mapping` (rev 45) |
| 2 · C ABI shim | Not started | Not started |
| 3 · Byte-exact round trip of every format | 4 of 7 formats | 4 of 7: Native, FITS (all encodings), FITS-Native, MOC; XML, YAML and STC-S wait on their channels |
| 4 · Full migration of `ast_tester/` | 38 of 55 programs fully ported, 2 of 3 harnesses | **62 of 81 programs fully ported, 3 of 3 harnesses** (below) |
| 5 · The ctests pass through the shim | Not started | Not started; the C suite is now about 2,760 ctests, most of them fixture-driven |
| 6 · Performance within 10% of C | Met in aggregate, 14 of 72 cases over 1.1× at 1M points | Met in aggregate at 0.79, 17 of 94 cases over 1.1×, all under 3 ns per point except MathMap and TimeMap |

### Test migration

The C `ast_tester/` directory has 101 `.c` files at the pin: 82 named `test*.c`, of which one is a helper, and 19 generators, comparators and harness helpers.
Of the 81 test programs:

- **62 are fully ported.**
- **8 are ported except for blocks that belong to the C API or cannot be expressed through typed values:** `testframe` (a picked-SkyAxis block, a port gap), `testfitschan` and `testchannel` (string attributes and `astTuneC`), `testpointset` (the options-string constructor), `testobject` (the handle registry), `testzoommap` (`AST__IMMUT`), `testchebymap` (an attribute ChebyMap does not expose), `testgrf3dlog` (checks a typed interface cannot reach).
- **6 wait on unported code:** `teststc`, `testxmlchan`, `teststcschan` and `testyamlchan` on the text channels; `testplotter` and `test_bbox_values` on PLplot.
- **5 test C's object, error or thread model** and have no Rust counterpart by design: `testimmutable`, `testobjectkeymap`, `testerror`, `testthreads`, `testplotcopy`; the first two and the last belong with the shim.

The third harness, the plot and grid smoke matrix, is `test_grid.rs`, so all three regression harnesses now run in Rust against the shared fixture tree, which `tools/fixtures/check_mirror.sh` holds byte-identical to upstream's on every pull request.

### Delivery order

| Step | October | Now |
|---|---|---|
| 0 Bootstrap | Done but for the nightly tier-3/4 job | Unchanged: no scheduled job exists |
| 1–4 Traits, simple Mappings, Frames, FrameSet | Done | Done |
| 5 Native serialization (JSON never built) | Done | Done |
| 6 Hard Mappings | Done | Done |
| 6a wcslib port | Not started | **Done**, and PAL and ERFA with it |
| 7 Sky, Spec, Time, Flux frames | Done | Done |
| 8 Channels | Channel, FitsChan, MocChan | Unchanged: YamlChan, StcsChan and XmlChan absent |
| 9 Regions | Done | Done |
| 10 Plot and Plot3D | Not started | **Done**, with the logging and SVG backends; `ast-plugins` still a stub |
| 11 Tier-1 completeness gate and full C-ABI coverage | Not reached | Not reached: the tier-1 half is the tracker above; the shim half is unstarted |
| 12 Cutover | Not started | Not started |

---

## 8. What remains

In order of size and of what each blocks.

### 1. The C ABI shim, and tiers 3 and 4 behind it

This is the design's stated purpose and the largest piece of work left, and nothing of it exists: no `ast.h`, no handle registry, no `astClone` / `astAnnul` reference counting, no `astBegin` / `astEnd` stack, no thread-local status, no variadic `astSet` expansion, no `catch_unwind` boundary, and neither of the two header-drift checks the design calls for.
Its scope, measured on the generated `ast.h` at the pin: 595 public function entry points and 828 macro names, and about 2,760 ctests to pass through it.
The Fortran interface (67 files, 8,659 lines of C) belongs with it.

What has been prepared: the attribute-string layer the shim's `astSet` and `astGet` will call is built and byte-checked against C; `hardening_replay` shows how an `AstError`'s message and contexts map onto `astPutErr`'s sequence; and `PLAN.md` §7 records the design decisions the shim must make before its registry is written, chiefly how to police `AST__IMMUT` across shared handles, where to keep `RefCount`, `Nobject`, `ObjSize` and the integer `astVersion`, and `Invert` and `Report` on a Frame that is not a FrameSet.
Until it exists, pyast, the Starlink applications and DS9 cannot try the port.

### 2. The three text channels

`YamlChan` (7,626 lines of C), `XmlChan` with its `xml.c` parser (8,529) and `StcsChan` (4,092) are the last product classes with no Rust counterpart, 20,247 lines in all, 11% of C's `src/*.c`.
They hold up goal 3 for three formats, four C test programs, and the Firefly use case in issue #12, which needs `YamlChan` to read Roman's ASDF/GWCS (the Roman data now keep the WCS arrays inline, so the ASDF binary-block question does not block a first version).
One decision is open before the first of them is ported: whether each carries a `KeyMap` or a `Node`, since `yamlchan.c` uses `SortBy` ordering as algorithm state.
Two C fixes to `stcschan.c` are waiting in `PLAN.md` §5 for the class to exist.

### 3. Graphics backends with external dependencies

The PGPLOT and PLplot `grf` backends (3,100 lines of C) are unported, `ast-plugins` is an 11-line stub whose doc comment still says it is blocked behind Plot, and `testplotter` and `test_bbox_values` wait on them.
The most complete backend in the repository, `EguiGrf`, lives in the unpublished demo crate; moving it to a library crate that depends on `egui` alone, and deciding whether that crate is `ast-plugins` with a feature per backend or one crate per backend, is a recorded user decision deferred on 2026-11-22.

### 4. The JavaScript API and an npm package (issue #12)

The one open issue.
The browser plotter proves the WebAssembly build works end to end, and the issue holds a layered proposal (a generic attribute interface over opaque `FrameSet`, `Frame`, `Mapping` and `FitsChan` types, one `Float64Array` per axis, 1-based axes, `NaN` for bad values both ways, thrown errors, `free()` plus `Symbol.dispose` with weak references, an ES module with async `init`) with answers from CARTA and Firefly.
Firefly's list of needs beyond the core, constructors for Frames and simple Mappings, `pickAxes` and `mapSplit`, `-TAB` with tables from JavaScript, the sky geometry methods, FitsChan warnings as a list, and a helper to pick an alternate WCS by `Ident`, is in the issue.
Nothing has been designed or built beyond the plotter's ad hoc binding, and the page is not hosted anywhere.

### 5. Open port gaps

`PLAN.md` holds about 50 rows marked OPEN, DEFERRED, PARTLY STARTED or UNSTARTED, none of which blocks a user of the ported classes.
Outside the items above, grouped:

- **FitsChan reads and writes (8):** the duplicate-keyword rule (C takes the last card, the port the first; one `testfitschanerrors` case), an alternate axis description's `PV` card written at the end rather than over the card the read used, a spectral FrameSet written without celestial axes from `RefRA` and `RefDec`, an error in an alternate description that does not fail the read, typed card getters that take an undefined value as a missing card, `is_finite()` tests where C tests `AST__BAD`, a write that takes eight times longer per `WCSAXES` axis (waiting on a C fix), and two families of read-error messages found by `hardening_replay`.
- **Mappings and Frames (13):** the MathMap compiler recurses where C's does not, PolyMap's `NiterInverse` has no upper limit (waiting on C), a full MatrixMap loaded with no elements, the heliographic rotation's inverse 1 to 2 ULP from C's, AZEL to ICRS at an Epoch of MJD 1e11, `pal::dcc2s` turning -0 into +0, `transform` not reporting, an infinite or NaN axis value formatted as `<bad>`, `ActUnt` of a picked Region, `pick_axes` of a Region returning a Frame, `Current` after `remap_frame`, `Report` of a Mapping added to a FrameSet, and `Invert` of a CmpFrame.
- **Regions and serialization (5):** no Region class takes attribute strings yet, a Region grid of no points gives one of C's two messages, a top-level PointSet dump does not load (by decision), the order of a corrupt dump's errors differs in 238 of 3,978 fuzz-corpus files, and the Native writer builds a description far larger than the text for an Object of many axes.
- **Plot (4):** six oblique Galactic sweep rows abort with too many breaks on macOS (§10), the Galactic meridian at longitude 180 drawn on the oblique COP header where C does not draw it, and two Plot3D cube fixtures that need an upstream row before they can be compared.
- **Performance only (3):** the `CmpMap` per-call set-up regression found by this review's `compare` run (§5), to be bisected and fixed or licensed; the simplifier builds a `TagTree` on every reduction; and `vmath::sin_cos`'s quadrant is a `floor` call in the SSE2 build.
- **Tooling (1):** about 2,300 `file.c:NNN` citations in `src/` comments are not re-anchored when the pin moves; the re-anchor tool handles only the audit checklists.

### 6. CI and release

- The nightly job for tiers 3, 4 and 5 that step 0 of the design calls for has never been created, so call-count parity, `ast-bench compare` and `bits` run only by hand; this review ran two of them.
- `cargo-semver-checks` is in the release checklist but not in CI.
- The fuzz targets run only by hand under a nightly toolchain.
- 0.1.0 is the only release, and Unreleased holds 169 entries (31 Added, 37 Changed, 101 Fixed), among them breaking changes: `AnyObject` is `#[non_exhaustive]`, `UnitMap::new`, `ShiftMap::new` and `CmpFrame::new` return `AstResult`, the MSRV is 1.87.
  A 0.2.0 release is due.

### 7. Documentation debt

- `docs/perf/README.md` cites 30 commits and 20 of them are not reachable from `main`: the native-library branch was rewritten before it merged, so the records' `commit=` headers name trees that no longer exist in this repository.
  The records are still valid measurements, but they cannot be rebuilt.
- The `ast-plugins` stub's doc comment says it is blocked behind Plot.
- 143 of the 145 open C quirks have not been filed upstream.

---

## 9. The October risks, revisited

**Risk 1, `cargo test --workspace` fails: unchanged, and CI does not need it.**
CI runs each crate's tests on its own, on Ubuntu and macOS, with every feature on Ubuntu, and the archive's tests from the packaged crate.
The command itself still turns on call counting for every crate at once.

**Risk 2, no CI for tiers 3–5: unchanged.**
Tier 3 cannot start without the shim; tiers 4 and 5 could run nightly today and do not.

**Risk 3, the pin was an unmerged branch tip: resolved.**
`norm-unit` merged on Oct 22 and the pin has been on C master through six more moves since, each with the freshness checks run and recorded.

**Risk 4, the duplicate-keyword FitsChan gap: unchanged**, excluded with a reason and gated.

**Risk 5, stale text in `PLAN.md`: recurred, and corrected in this review's branch.**
Five statements had drifted: the Plot row said in progress with all seven stages done, the Plot3D row named an unmerged branch, the absent-classes paragraph still listed Plot, the tier-4 row said no test runs C live, and the simplify tracker row said 17 manifest rows were deferred where the list is empty and all 518 run.
The design spec's status notes for steps 6a and 10 said not started; both are done, and rev 46 records it.
A status page that is right only on review day is the pattern to break (§10).

---

## 10. New risks

**1 → The shim is now the only large unported piece, and it is the hardest to test incrementally.**
Everything the shim wraps is verified, so a defect found through it will be the shim's.
But tier 3 is all or nothing: a C test program links or it does not.
The shim needs its own staging plan, with the handle registry, the status protocol and `astSet` landing and tested through small C programs before any `ast_tester` program is attempted.

**2 → Platform dependence has entered the gates.**
The wcslib and PAL/ERFA golden values are checked on macOS aarch64 only, since the captures hold that libm's bits, and are ignored elsewhere.
Six grid-geometry rows abort on macOS with too many breaks in a curve that lies on the projection's native seam, where the sign of a rounding residual in a rotation matrix built with the platform libm decides which edge each point lands on; on Linux the port matches C byte for byte and the rows are gated on Linux only.
Both are recorded with their cause, and neither is a port defect, but each is a check that passes on one platform by not running on the other.

**3 → The vectorized kernels are a standing last-bit divergence from C.**
Twenty-two projection directions and the FK4/FK5 steps give results within measured ULP bounds of C rather than C's bits, so a transform-oracle section whose path crosses them is compared within a tolerance, and a future C change in those paths will be harder to tell from drift.
The per-value entries keep C's bits and the bounds are asserted, so this is contained, but it is the first class of relaxation that grew in this period rather than shrank.

**4 → The upstream question backlog is unfiled.**
145 open quirk entries, 2 with an issue.
The loop that fixed 120 C defects ran on pull requests written here; the questions that need a maintainer's decision are accumulating in a file upstream does not read.

**5 → The performance gate caught a regression only because this review ran it.**
No record was taken between the end of October and today, and in that time a 12 to 20% per-call slowdown against the port's own October timings entered `CmpMap` unnoticed (§5); the port is still about 12 times faster than C on those calls, and the slowdown is small in absolute terms, but `CmpMap` wraps nearly every FrameSet's Mapping, and the gate exists for exactly this.
This review's `bits` run shows every bit change since October is a documented behavior change, but neither run is a committed record, and the `compare` gate's base is a commit chosen by hand each time.

---

## 11. The pattern since October

October's conclusion was that the discipline of porting C's structure rather than approximating it had become mechanical, and that the remaining risk was the order of work: the core done, the shim untouched.

The six weeks since confirm the first half.
Plot and Plot3D, the two classes with the most irreducible numerical fiddliness in AST, went in with their call logs compared byte for byte against C from the first stage, and the only differences left are ones the port's types rule out.
The native libraries went in bit for bit, with a differential test per routine and a golden file to outlive the C, and the speed-ups were kept or rejected one measurement at a time.
The hardening sweep made the method sharper: a fuzzer finds the input, C says what the right answer is, and a replay tool settles each case before anyone reads code.
The port ported C's grid-geometry gate as a gate of its own, so the curve drawer is now held to the sky rather than to C's log.

The second half is unchanged.
Three product classes and the shim remain, and the shim is the one that lets anyone outside this repository use the port.
Issue #12 shows there are three projects waiting to.

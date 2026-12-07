# Boundary descent validation, stage 1: the C probe and the center-rule check — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hold the Mocs the Starlink/ast pull request 124 C library makes of every STC-S corpus document to the cdshealpix center rule and to C's own exhaustive setting, time the PR head against the pin and the port, and report every disagreement as a numbered finding for the C work.

**Architecture:** A C probe in `tools/oracle_fixtures/` reads the corpus through the PR-head library and prints a generated Rust module of string MOCs, as the other probes do; a Rust test in the regions area program reads those strings back through the port's `MocChan` and compares the cells with the center-rule oracle, exhaustively at order 8 and through the CDS bracket's boundary band at orders 10 and 12, and with cdshealpix's own cone center mode for the documents made of Circles.
A timing script runs the probe against the PR build and the pin build and a Rust example against the port, and writes one `docs/perf/` table; a report quotes it and lists the findings.

**Tech Stack:** C against `libast` (cmake builds of the submodule at the pin and at `/lscratch/timj/ast-pr124`), Rust 2024 tests in `starlink-ast`, the `cdshealpix`, `moc` and `stc-s` crates in tests only, bash.

**Spec:** `docs/superpowers/specs/2026-12-06-moc-boundary-descent-validation-design.md`

## Global Constraints

- The pin `reference/starlink-ast` stays at `82aabf65`; the submodule gitlink is never staged.
- The PR head is built at `/lscratch/timj/ast-pr124`; the head captured is cited by hash in the generated file (`AST_HEAD` in the `probes.tsv` env column) and nothing else is frozen at `380ff80f`.
- `/sdf/home/t/timj/WORK/ast` is never touched.
- The fixture tree `crates/starlink-ast/tests/fixtures/stcs/` does not change; new expectations live in `crates/starlink-ast/tests/stcs_moc_oracle/cases.rs`.
- The CDS crates (`cdshealpix`, `moc`, `stc-s`) are used only in `starlink-ast` tests.
- Every comparison is cell for cell with zero differences; a case that cannot be compared goes in a named exclusion list with its reason and a companion test, never in a skip or a tolerance.
- A disagreement between C and the oracle is a finding for the C pull request, numbered in the report, reproduced in C terms (document, order, cell and its center); it is never patched around in the oracle or the test.
- Every source file opens with `// Copyright 2026 Association of Universities for Research in Astronomy (AURA)` and `// SPDX-License-Identifier: LGPL-3.0-or-later` (C comment form in `.c`, `#` form in `.sh`, after the shebang).
- One sentence per line and American spelling in Markdown; rendered Rust docs carry no C file or line citations.
- Before every commit: `cargo fmt --all`, then `"$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings`; commit with `SKIP=cargo-clippy`; stage files by name; never push.
- Every commit message ends with the two paragraphs `Generated with AI` and `Co-Authored-By: SLAC AI`.
- Never commit `docs/perf/2026-10-29-linux-x86_64-native.tsv`, `roman-linux.txt`, build directories or `.superpowers/`.
- A probe built by the Makefile binds its libraries through RPATH to the chosen build; a run whose `ldd` shows a `libast_pal` outside that build directory is wrong and must not be recorded.

## Review Focus

- A corpus row added after the capture whose Region the port reads but `CASES` lacks: the test must fail, not pass by omission (Task 4, `every_corpus_row_is_accounted_for`).
- A C Moc whose MocLength is 0 (the one-arcsecond Circle): the empty string must read back as an empty Moc and the pair must be named in `EMPTY_AT_ORDER`, since an empty pair compares nothing (Task 3 smoke test and Task 4).
- A document whose CDS overlap set is the whole sky (the AllSky rows): the band oracle must return the whole sky at order 10 without enumerating centers, and the exclusion companion must see it differ from C's empty Moc (Task 2 test and Task 4 companion).
- A probe binary that silently loads the conda environment's `libast_pal`: the timing script must refuse to record such a run (Task 5, the `ldd` check).
- A `--exhaustive-max` argument the probe does not understand, or an order below 8: usage on standard error and exit status 2, so a mistyped timing run cannot write a half table (Task 3).

---

### Task 1: Share the corpus reader and the oracle's helpers

The corpus test owns the corpus reader and two helpers the new test needs; move them to `common` without changing behavior.

**Files:**
- Create: `crates/starlink-ast/tests/common/stcs_corpus.rs`
- Modify: `crates/starlink-ast/tests/common/mod.rs` (add `pub mod stcs_corpus;`)
- Modify: `crates/starlink-ast/tests/common/stcs_oracle.rs` (gain `cells_with_centers`, `range_cells`)
- Modify: `crates/starlink-ast/tests/test_stcschan_corpus.rs` (import what moved)

**Interfaces:**
- Produces, in `common::stcs_corpus`: `pub struct Document { pub name: String, pub moc_order: Option<u8>, pub stcs_crate: Option<bool>, pub indent: bool }`, `pub fn corpus_dir() -> PathBuf`, `pub fn file(name: &str, ext: &str) -> PathBuf`, `pub fn text_of(name: &str) -> String`, `pub fn documents() -> Vec<Document>`, `pub const NOT_A_REGION: &[(&str, &str)]`, `pub const NOT_A_SKY_AREA: &[(&str, &str)]`, `pub const CENTER_RULE_EXCLUDED: &[(&str, &str)]`, all moved verbatim (doc comments included) from `test_stcschan_corpus.rs`.
- Produces, in `common::stcs_oracle`: `pub fn cells_with_centers<'a>(cells: impl Iterator<Item = &'a u64>, order: u8) -> String` and `pub fn range_cells(moc: &HpxMoc, order: u8) -> Vec<u64>`, moved verbatim.

- [ ] **Step 1: Move the items**

Cut `Document`, `corpus_dir`, `file`, `text_of`, `documents`, `NOT_A_REGION`, `NOT_A_SKY_AREA` and `CENTER_RULE_EXCLUDED` from `test_stcschan_corpus.rs` into the new `common/stcs_corpus.rs` (module doc: the rows of `corpus.txt` and the lists of documents the comparisons name, shared by the corpus test and the C Moc oracle test), making each `pub`; cut `cells_with_centers` and `range_cells` into `common/stcs_oracle.rs`.
Add `use crate::common::stcs_corpus::{...}` and the two oracle imports to `test_stcschan_corpus.rs`.
`EMPTY_AT_ORDER` and `CDS_MOC_EXCLUDED` stay where they are: one is order-specific, the other CDS-specific.

- [ ] **Step 2: Run the corpus tests**

Run: `cargo test -p starlink-ast --test regions test_stcschan_corpus::`
Expected: every test passes, and the count of tests run is the one the previous commit gives.

- [ ] **Step 3: Format, lint, commit**

```bash
cargo fmt --all && "$(dirname "$(which cargo)")/cargo-clippy" clippy --workspace --all-targets -- -D warnings
git add crates/starlink-ast/tests/common/stcs_corpus.rs crates/starlink-ast/tests/common/mod.rs crates/starlink-ast/tests/common/stcs_oracle.rs crates/starlink-ast/tests/test_stcschan_corpus.rs
SKIP=cargo-clippy git commit -m "Share the STC-S corpus reader between its tests"
```

---

### Task 2: The bracket-band and CDS center-mode oracles

**Files:**
- Modify: `crates/starlink-ast/tests/common/stcs_oracle.rs`
- Create: `crates/starlink-ast/tests/test_stcs_moc_oracle.rs`
- Modify: `crates/starlink-ast/tests/regions/main.rs` (add `#[path = "../test_stcs_moc_oracle.rs"] mod test_stcs_moc_oracle;` in alphabetical place)

**Interfaces:**
- Consumes: `cds_bracket(text, order) -> Result<(HpxMoc, HpxMoc), OracleError>` (full-in set, overlap set), `range_cells`, `CenterRule` and its `Pred`.
- Produces: `pub fn center_rule_band_cells(text: &str, order: u8) -> Result<HpxMoc, OracleError>` in `common::stcs_oracle`: the full-in cells of the CDS bracket at `order`, plus every cell of the overlap set that is not fully inside whose center the document's predicate holds, as a range MOC; the band is `overlap.minus(&full)` flattened, never the flattened overlap set (a near-whole-sky document has 201 million cells at order 12); the bracket's error when the moc crate refuses the document. (Ruling after Task 3: Task 2 landed these two functions returning `BTreeSet<u64>`; Task 4 changes them to `HpxMoc` and adapts Task 2's tests, which flatten at order 8 only.)
- Produces: `pub fn cds_center_cells(text: &str, order: u8) -> Result<HpxMoc, OracleError>` in `common::stcs_oracle`, through a `CdsCenter` visitor built as `CdsBracket` is: a Circle is `cdshealpix::nested::cone_coverage_centers(order, lon, lat, radius)` as a `RangeMOC` through `from_cells`; AllSky the whole sky; Not, Union, Intersection and Difference are `not`, `or`, `and` and `xor` of the `RangeMOC`s; every other shape, and a PositionInterval, is `Err(OracleError::Unsupported("the CDS crates have no center mode for a <shape>"))`; the result is a range MOC at `order`.

- [ ] **Step 1: Write the failing tests** in `test_stcs_moc_oracle.rs` (header comment: the C Moc oracle test, stage 1 of the design; module doc says what the file compares)

```rust
#[test]
fn the_band_oracle_agrees_with_every_center_at_order_8() {
    let mut compared = 0;
    for doc in documents() {
        let text = text_of(&doc.name);
        let Ok(band) = center_rule_band_cells(&text, 8) else { continue };
        let every = center_rule_cells(&text, 8).expect("a bracketed document has a predicate");
        assert_eq!(band, every, "{}: the band oracle differs from every center; band only: [{}], every only: [{}]",
            doc.name, cells_with_centers(band.difference(&every), 8), cells_with_centers(every.difference(&band), 8));
        compared += 1;
    }
    assert!(compared >= 15, "only {compared} documents have a bracket");
}

#[test]
fn the_cds_center_mode_agrees_with_every_center_at_order_8() {
    let mut compared = 0;
    for doc in documents() {
        let text = text_of(&doc.name);
        let Ok(cds) = cds_center_cells(&text, 8) else { continue };
        let every = center_rule_cells(&text, 8).expect("a Circle document has a predicate");
        assert_eq!(cds, every, "{}: the CDS center mode differs from every center; CDS only: [{}], every only: [{}]",
            doc.name, cells_with_centers(cds.difference(&every), 8), cells_with_centers(every.difference(&cds), 8));
        compared += 1;
    }
    assert!(compared >= 5, "only {compared} documents are Circles alone");
}

#[test]
fn the_cds_center_mode_covers_cones_only() {
    assert!(matches!(cds_center_cells(&text_of("polygon"), 8), Err(OracleError::Unsupported(_))));
    assert!(cds_center_cells(&text_of("adass2010-figure1-nobox"), 8).is_ok());
}

#[test]
fn the_band_oracle_refuses_what_the_moc_crate_refuses() {
    assert!(matches!(center_rule_band_cells(&text_of("adass2010-figure1"), 10), Err(OracleError::Unsupported(_))));
}

#[test]
fn the_band_oracle_covers_the_sky_for_allsky() {
    assert_eq!(center_rule_band_cells(&text_of("allsky"), 10).unwrap().len(), 12 << 20);
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p starlink-ast --test regions test_stcs_moc_oracle::`
Expected: compile error, `center_rule_band_cells` and `cds_center_cells` not found.

- [ ] **Step 3: Implement `center_rule_band_cells` and `cds_center_cells`**

Give `CenterRule` a private candidate set: every cell at its order (today's behavior, `CenterRule::new`) or a listed `Vec<u64>` whose centers are computed on the fly with `cdshealpix::nested::center`, and make `cells(&self, pred)` iterate whichever it holds.
`center_rule_band_cells` takes the bracket, lists `range_cells(&overlap, order)` less `range_cells(&full, order)` as candidates, runs the visitor and unions the full-in cells into the result.
The compound visitor builds predicates only, so `new_compound_visitor` need not carry the candidates.
`CdsCenter` is a second visitor beside `CdsBracket` with `Value = HpxMoc`; its module comment says cdshealpix offers a center mode for cones alone.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p starlink-ast --test regions test_stcs_moc_oracle:: test_stcschan_corpus::`
Expected: all pass; the band test compares at least 15 documents.

- [ ] **Step 5: Format, lint, commit**

```bash
git add crates/starlink-ast/tests/common/stcs_oracle.rs crates/starlink-ast/tests/test_stcs_moc_oracle.rs crates/starlink-ast/tests/regions/main.rs
SKIP=cargo-clippy git commit -m "Add center-rule oracles over the CDS bracket's band and the cone center mode"
```

---

### Task 3: The C probe and its first capture from the PR head

**Files:**
- Create: `tools/oracle_fixtures/stcs_moc_probe.c`
- Modify: `tools/oracle_fixtures/Makefile` (add `stcs_moc_probe` to `PROGS`)
- Modify: `tools/oracle_fixtures/probes.tsv` (one row)
- Create: `crates/starlink-ast/tests/stcs_moc_oracle/cases.rs` (generated)
- Modify: `crates/starlink-ast/tests/test_stcs_moc_oracle.rs` (include the module, smoke test)

**Interfaces:**
- Consumes: the C library's `astStcsChan`, `astRead`, `astMoc`, `astAddRegion`, `astGetMocString` (call once with `mxsize` 0 for the size, then with a buffer; the string is not null-terminated), `astCopy`, `astSetPutErr`; `check_stcs_corpus.c`'s `source` and `read_stcs` (`reference/starlink-ast/ast_tester/check_stcs_corpus.c`) as the model for feeding a document to an StcsChan.
- Produces the generated module, which later tasks read:

```rust
// Generated by tools/oracle_fixtures/stcs_moc_probe.c. Do not edit.
// Captured from Starlink/ast <AST_HEAD>.
/// The commit of Starlink/ast the library was built from, `AST_HEAD` in the environment, or "unknown".
pub const HEAD: &str = "...";
/// `(document, MaxOrder, MinOrder as reported after the add, MocLength, string MOC)` for every
/// corpus document that reads to a Region astAddRegion makes a Moc of, at MaxOrder 8, 10 and 12
/// with MinOrder left at its default.
pub type Case = (&'static str, i32, i32, i32, &'static str);
pub const CASES: &[Case] = &[ ... ];
/// `(document, MaxOrder, MocLength of the default Moc XOR the Moc with MinOrder equal to MaxOrder)`,
/// at MaxOrder 8 and 10.
pub type Xor = (&'static str, i32, i32);
pub const XORS: &[Xor] = &[ ... ];
/// `(document, status, the first error message)` for a document that reads to a Region astAddRegion
/// makes no Moc of.
pub const NO_MOC: &[(&'static str, i32, &'static str)] = &[ ... ];
```

- The probe's contract: run from `crates/starlink-ast/tests/fixtures`; reads the first word of each non-comment line of `stcs/corpus.txt` as a document name and `stcs/<name>.stcs` as its text; reads each through an StcsChan with `ReportLevel=3,StcsArea=1,StcsCoords=0,StcsProps=0`; a document whose read fails, gives no object or gives an object that is not a Region is passed over in silence; optional `--exhaustive-max N` (default 10, at least 8) bounds the orders at which the exhaustive Moc is built; anything else on the command line, or N below 8, prints a usage line on standard error and exits with status 2.
- Standard error carries one tab-separated row per Moc built: `document	order	setting	seconds	moclength	xor`, where `setting` is `default` or `exhaustive`, `seconds` the wall time of `astAddRegion` by `clock_gettime(CLOCK_MONOTONIC)` with six decimals, and `xor` the XOR MocLength on an `exhaustive` row and `-` on a `default` row; standard output and standard error are flushed after each document.
- The XOR is `checkSameCells`'s: `astCopy` the default Moc and `astAddRegion( copy, AST__XOR, exhaustive )`.
- A status set by `astAddRegion` is cleared with `astClearStatus` after the `NO_MOC` entry is recorded, so one document cannot stop the rest.
- Each document's Mocs are built in a forked child process whose rows reach the parent through a pipe, because the library segfaults on `geo-c` (a SkyFrame with System Unknown) at the pin and at the PR head; a child killed by a signal is recorded as `NO_MOC` row `(name, -<signal number>, "signal <N> (<strsignal text>) in astAddRegion at MaxOrder <order>")`, and the `NO_MOC` doc comment says the status is `astStatus`'s code, or minus the signal when the library crashed. The crash is Finding 1 of the report, which this task creates with that section.

- [ ] **Step 1: Write the smoke test** in `test_stcs_moc_oracle.rs`, with the module included as `test_region_moc_add_oracle.rs` includes its own (`#[rustfmt::skip]`, `#[allow(clippy::excessive_precision)]`, `#[path = "stcs_moc_oracle/cases.rs"] mod cases;`)

```rust
/// C's string MOC read back through the port, flattened to `order`.
fn c_cells(case: &cases::Case) -> BTreeSet<u64> {
    let (name, order, _, length, text) = *case;
    let mut ch = MocChan::from_string(text);
    let moc = match ch.read() {
        Ok(Some(AnyObject::Moc(moc))) => moc,
        Ok(None) if text.is_empty() => Moc::new(),
        other => panic!("{name} at order {order}: the string MOC does not read: {other:?}"),
    };
    assert_eq!(i64::try_from(moc.moc_length().unwrap()).unwrap(), i64::from(length), "{name} at order {order}: MocLength");
    flat_cells(&moc, u8::try_from(order).unwrap())
}

#[test]
fn every_c_moc_reads_back_with_its_length() {
    assert!(!cases::CASES.is_empty());
    assert_ne!(cases::HEAD, "unknown", "the capture must name the C commit");
    for case in cases::CASES {
        c_cells(case);
    }
}
```

Check how the port reads an empty MOC string before relying on the `Ok(None)` arm: `MocChan::from_string("")` then `read()`; if it gives an empty Moc, drop the arm.

- [ ] **Step 2: Write the probe, add it to the Makefile and the table**

The `probes.tsv` row, tab-separated: `stcs_moc_probe	make	fixtures	AST_HEAD=380ff80f	-	crates/starlink-ast/tests/stcs_moc_oracle/cases.rs	captured from the head of Starlink/ast pull request 124 named by AST_HEAD, ahead of the pin; recapture when it moves`.
The probe's header comment documents the contract above and the capture command of Step 3.

- [ ] **Step 3: Capture from the PR head**

```bash
AST_REFERENCE=/lscratch/timj/ast-pr124 tools/oracle_fixtures/check_probes_fresh.sh --write stcs_moc_probe
ldd tools/oracle_fixtures/stcs_moc_probe | grep libast   # every libast* path is under /lscratch/timj/ast-pr124/build
```

Expected: `stcs_moc_probe WROTE crates/starlink-ast/tests/stcs_moc_oracle/cases.rs`; the file's second line cites `380ff80f`; it has about 40 documents, each at three orders, and `XORS` rows at 8 and 10 for each.
Run time is a few minutes (the exhaustive setting at order 10).

- [ ] **Step 4: Check the table and the smoke test**

```bash
tools/oracle_fixtures/check_probes_fresh.sh stcs_moc_probe        # against the pin
(cd crates/starlink-ast/tests/fixtures && ../../../../tools/oracle_fixtures/stcs_moc_probe --bogus; echo "exit $?")
(cd crates/starlink-ast/tests/fixtures && ../../../../tools/oracle_fixtures/stcs_moc_probe --exhaustive-max 7; echo "exit $?")
cargo test -p starlink-ast --test meta test_probes_table::
cargo test -p starlink-ast --test regions test_stcs_moc_oracle::
```

Expected: `stcs_moc_probe KNOWN captured from the head ...`; both misuses print one usage line and `exit 2`; the table test passes; the smoke test passes.
If the smoke test fails on a string the port's `MocChan` cannot read, that is a port finding of its own: record it in the report draft and stop with `DONE_WITH_CONCERNS`.

- [ ] **Step 5: Format, lint, commit**

```bash
git add tools/oracle_fixtures/stcs_moc_probe.c tools/oracle_fixtures/Makefile tools/oracle_fixtures/probes.tsv crates/starlink-ast/tests/stcs_moc_oracle/cases.rs crates/starlink-ast/tests/test_stcs_moc_oracle.rs
SKIP=cargo-clippy git commit -m "Capture the PR 124 library's Mocs of the STC-S corpus"
```

---

### Task 4: The comparison tests

**Files:**
- Modify: `crates/starlink-ast/tests/test_stcs_moc_oracle.rs`
- Modify: `docs/reports/2026-12-06-moc-boundary-descent-validation.md` (Task 3 created it with Finding 1; add a section per new finding)

**Interfaces:**
- Consumes: `cases::{CASES, XORS, NO_MOC, HEAD}`, `c_moc` (Task 3's reader of a `CASES` row into the port's `Moc`, asserting MocLength), `center_rule_cells`, `center_rule_band_cells`, `cds_center_cells`, `cells_with_centers`, `range_cells`, `HpxMoc`, `documents`, `text_of`, `NOT_A_REGION`, `NOT_A_SKY_AREA`, `CENTER_RULE_EXCLUDED`, and the port's `StcsChan` read as `test_stcschan.rs`'s `read_doc(text, true, false, false)` does (copy its five lines; `test_stcschan.rs` is not a module of this file).
- Produces, in `common::stcs_oracle`: `pub fn moc_ranges(moc: &Moc, order: u8) -> HpxMoc`, the port's Moc as a range MOC at `order` built with `RangeMOC::from_cells` from its `(order, npix)` cells (`moc.get_cell(i)` for `i` in `0..moc_length`), never by flattening; and the change of `center_rule_band_cells` and `cds_center_cells` to return `HpxMoc` (the band from `overlap.minus(&full)`), with Task 2's tests adapted: at order 8 they compare `range_cells(&moc, 8)` collected into a `BTreeSet` with `center_rule_cells`, and the AllSky test compares with the moc crate's full-domain MOC at order 10 instead of counting cells.
- Produces, in the test file: `fn c_ranges(case: &cases::Case) -> HpxMoc` (`moc_ranges` of `c_moc(case)`), `fn c_cells(case) -> BTreeSet<u64>` for order 8 only (`range_cells` of `c_ranges`), and `fn differing(a: &HpxMoc, b: &HpxMoc, order: u8) -> (usize, String, String)`: the count of cells in `a.xor(b)` and, for `a.minus(b)` and `b.minus(a)`, up to ten cells with their centers through `cells_with_centers` (take ten from `flatten_to_fixed_depth_cells()` lazily; never flatten a whole MOC at orders 10 or 12).
- Produces three lists in the test file, each `(name, order, reason)` or `(name, reason)` with a companion assertion:
  - `const NO_BRACKET: &[(&str, &str)]`: documents the moc crate refuses, so that at orders 10 and 12 C's XOR check is their only test; the companion asserts `center_rule_band_cells(text, 10)` is still `Err`.
  - `const EMPTY_AT_ORDER: &[(&str, i32, &str)]`: pairs whose C Moc and oracle set are both empty, so they compare nothing; the companion asserts both are still empty.
  - `const C_FINDINGS: &[(&str, i32, &str)]`: rows where C disagrees with the oracle, each naming the finding's number in the report; the companion asserts the row still differs, so the fix upstream removes the entry.
  - `const CDS_CENTER_DOCUMENTS: &[&str]`: the documents cdshealpix's center mode covers, Circles alone under Not, Union, Intersection and Difference; the test asserts `cds_center_cells` succeeds for exactly these.

- [ ] **Step 1: Write the tests**

```rust
#[test]
fn c_agrees_with_its_own_exhaustive_search() {
    for &(name, order, xor) in cases::XORS {
        assert_eq!(xor, 0, "{name} at order {order}: the default and exhaustive Mocs differ in {xor} cells");
    }
    for &(name, order, ..) in cases::CASES.iter().filter(|c| c.1 <= 10) {
        assert!(cases::XORS.iter().any(|x| x.0 == name && x.1 == order), "{name} at order {order} has no XOR row");
    }
}

#[test]
fn every_c_moc_matches_the_center_rule() {
    let mut compared = 0;
    for case in cases::CASES {
        let (name, order, ..) = *case;
        if listed(CENTER_RULE_EXCLUDED, name) || listed_at(C_FINDINGS, name, order) { continue; }
        let text = text_of(name);
        let order_u8 = u8::try_from(order).unwrap();
        let c = c_ranges(case);
        let oracle: HpxMoc = if order == 8 {
            let every = center_rule_cells(&text, 8).unwrap_or_else(|e| panic!("{name}: the oracle refuses it: {e}"));
            RangeMOC::from_fixed_depth_cells(8, every.into_iter(), None)
        } else if listed(NO_BRACKET, name) {
            continue;
        } else {
            center_rule_band_cells(&text, order_u8).unwrap_or_else(|e| panic!("{name} at order {order}: no bracket: {e}; add it to NO_BRACKET"))
        };
        let (n, c_only, oracle_only) = differing(&c, &oracle, order_u8);
        assert!(n == 0, "{name} at order {order}: C and the oracle differ in {n} cells; only in C: [{c_only}]; only in the oracle: [{oracle_only}]");
        if listed_at(EMPTY_AT_ORDER, name, order) {
            assert!(c.is_empty(), "{name} at order {order}: now has cells; remove it from EMPTY_AT_ORDER");
        } else {
            assert!(!c.is_empty(), "{name} at order {order}: both empty, so nothing is compared; list it in EMPTY_AT_ORDER");
        }
        compared += 1;
    }
    // About 32 documents at three orders, less the excluded and the bracket-less rows; a floor against a list that swallows the corpus.
    assert!(compared >= 50, "only {compared} rows compared");
}

#[test]
fn every_c_moc_matches_the_cds_center_mode() {
    for case in cases::CASES {
        let (name, order, ..) = *case;
        let covered = CDS_CENTER_DOCUMENTS.contains(&name);
        match cds_center_cells(&text_of(name), u8::try_from(order).unwrap()) {
            Err(e) => assert!(!covered, "{name}: in CDS_CENTER_DOCUMENTS but the CDS center mode refuses it: {e}"),
            Ok(cds) => {
                assert!(covered, "{name}: the CDS center mode covers it; add it to CDS_CENTER_DOCUMENTS");
                if listed(CENTER_RULE_EXCLUDED, name) || listed_at(C_FINDINGS, name, order) { continue; }
                let (n, c_only, cds_only) = differing(&c_ranges(case), &cds, u8::try_from(order).unwrap());
                assert!(n == 0, "{name} at order {order}: C and the CDS center mode differ in {n} cells; only in C: [{c_only}]; only in CDS: [{cds_only}]");
            }
        }
    }
}

#[test]
fn no_moc_rows_are_the_documents_that_are_not_sky_areas() {
    let no_moc: BTreeSet<&str> = cases::NO_MOC.iter().map(|r| r.0).collect();
    let listed: BTreeSet<&str> = NOT_A_SKY_AREA.iter().map(|r| r.0).collect();
    assert_eq!(no_moc, listed);
    for &(name, _, _) in cases::NO_MOC {
        assert!(matches!(center_rule_cells(&text_of(name), 8), Err(OracleError::NoSpace | OracleError::Frame(_))), "{name}: the oracle does not refuse it as C does");
    }
}

#[test]
fn every_corpus_row_is_accounted_for() {
    // Every document is in CASES at all three orders, in NO_MOC, or one the port reads as no Region;
    // and every CASES and NO_MOC name is a document.
}

#[test]
fn every_exclusion_still_holds() {
    // CENTER_RULE_EXCLUDED: C's Moc is empty at every order and the oracle's set is not (or the oracle gives NoArea for position).
    // NO_BRACKET: center_rule_band_cells(text, 10) is Err.
    // EMPTY_AT_ORDER: the C Moc and center_rule_cells (order 8) or center_rule_band_cells are both empty.
    // C_FINDINGS: c_ranges differs from the oracle at that order.
    // Every name in the four lists is a document, and NO_BRACKET names are not in CENTER_RULE_EXCLUDED.
}
```

`listed(list, name)` and `listed_at(list, name, order)` are two-line helpers.
The `#[allow(dead_code, ...)]` on the `cases` include goes once every constant is read.

- [ ] **Step 2: Run and populate the lists**

Run: `cargo test -p starlink-ast --test regions test_stcs_moc_oracle::`
Populate `NO_BRACKET` from the band oracle's errors (the Box rows of cds-moc-rust issue 19, the rows whose unit is not degrees, `position`), `EMPTY_AT_ORDER` from the empty pairs (expect `circle-arcsec`), each with its reason, and `CDS_CENTER_DOCUMENTS` from the documents `cds_center_cells` accepts.
A disagreement with the CDS center mode is a finding like any other.
A row where C's cells differ from the oracle is a finding: do not change the oracle or the lists to make it pass.
Write the finding into `docs/reports/2026-12-06-moc-boundary-descent-validation.md` as `### Finding N` with the document, the order, the differing cells with their centers in degrees from the test's message, and which side holds each cell; add the row to `C_FINDINGS` as `(name, order, "finding N")`; report `DONE_WITH_CONCERNS` naming the findings.

- [ ] **Step 3: Run the whole regions program and the meta checks**

Run: `cargo test -p starlink-ast --test regions test_stcs_moc_oracle:: && cargo test -p starlink-ast --test meta`
Expected: all pass (`test_area_membership`, `test_source_headers`, `test_probes_table` included).

- [ ] **Step 4: Format, lint, commit**

```bash
git add crates/starlink-ast/tests/test_stcs_moc_oracle.rs   # and the report if a finding was written
SKIP=cargo-clippy git commit -m "Hold the PR 124 library's Mocs to the center rule"
```

---

### Task 5: The timing tooling

**Files:**
- Create: `crates/starlink-ast/examples/stcs_moc_time.rs`
- Create: `tools/oracle_fixtures/time_stcs_moc.sh`
- Modify: `tools/oracle_fixtures/README.md` (a section naming the probe, the example and the script)

**Interfaces:**
- Consumes: the probe's standard-error row format and `--exhaustive-max`; the port's `StcsChan::from_string`, `set_stcs_area(true)`, `config_mut().set_report_level(3)`, `read()`, `as_region()`, `Moc::new`, `set_max_order`, `set_min_order`, `add_region(CmpOperator::Or | CmpOperator::Xor, ..)`, `moc_length()`.
- Produces:
  - `stcs_moc_time <fixtures-dir> <exhaustive-max>`: for each corpus document that reads to a Region the port makes a Moc of, at orders 8, 10 and 12, prints to standard output the probe's row format (`document	order	setting	seconds	moclength	xor`), `default` always, `exhaustive` when the order is at most the maximum, the XOR by cloning the default Moc and adding the exhaustive one with `CmpOperator::Xor`; a document the port makes no Moc of is passed over; a wrong argument count prints usage and exits 2.
  - `time_stcs_moc.sh <pr-worktree> <out.tsv> [exhaustive-max]` (default 12): builds the probe against the PR worktree with `make -s -B -C tools/oracle_fixtures REF=<pr-worktree> stcs_moc_probe` and copies the binary to a scratch name, builds it against the pin, checks each binary's `ldd` shows every `libast*` under its build directory (exit 1 with the paths otherwise), builds the example with `cargo build --release -p starlink-ast --example stcs_moc_time`, runs the three from `crates/starlink-ast/tests/fixtures`, and writes `<out.tsv>`: header lines `# date=<UTC> commit=<repo HEAD> pr=<git -C <pr-worktree> rev-parse --short HEAD> pin=<submodule short HEAD>`, `# machine=<uname -m>; <uname -sr>; <model name from /proc/cpuinfo>`, `# load=<uptime load averages> before and after`, `# rustc=<rustc -V> profile=release`, `# c=cmake Release of the two submodule checkouts`, then `engine	document	order	setting	seconds	moclength	xor` with `engine` one of `c-pr`, `c-pin`, `rust`.
  - The script runs engines in the order `c-pr`, `c-pin`, `rust` and prints one line per engine as it finishes, so a background run can be followed.

- [ ] **Step 1: Write the example and the script**

- [ ] **Step 2: Smoke-run at order 8**

Run: `tools/oracle_fixtures/time_stcs_moc.sh /lscratch/timj/ast-pr124 /tmp/stcs-moc-smoke.tsv 8`
Expected: finishes in about a minute; the table has `c-pr`, `c-pin` and `rust` rows for the same documents; every `exhaustive` row's `xor` is 0 for `c-pr`; the `c-pin` rows at the default setting show the old search (some `xor` values are not 0, the islands and corners the news fragment names).
Do not commit the smoke table.

- [ ] **Step 3: README section, format, lint, commit**

```bash
git add crates/starlink-ast/examples/stcs_moc_time.rs tools/oracle_fixtures/time_stcs_moc.sh tools/oracle_fixtures/README.md
SKIP=cargo-clippy git commit -m "Time astAddRegion on the corpus against the pin and the port"
```

---

### Task 6: The full timing run and the report

The controller starts the full run in the background between Tasks 5 and 6 (`tools/oracle_fixtures/time_stcs_moc.sh /lscratch/timj/ast-pr124 /tmp/stcs-moc-full.tsv 12 > /tmp/stcs-moc-full.log 2>&1 &`); it takes some hours (the exhaustive setting at order 12 is about 93 s per document on the PR head and 198 s on the pin, by the PR's own numbers).
Task 6 is dispatched when it has finished.

**Files:**
- Create: `docs/perf/<run date UTC>-linux-x86_64-moc-boundary-descent.tsv` (the full run's table, copied verbatim)
- Modify: `docs/perf/README.md` (one table row)
- Create or modify: `docs/reports/2026-12-06-moc-boundary-descent-validation.md`

**Interfaces:**
- Consumes: the full table; `cases::HEAD`; the `C_FINDINGS` list and any finding sections Task 4 wrote.

- [ ] **Step 1: Check the run**

Every `c-pr` `exhaustive` row has `xor` 0 at orders 8, 10 and 12; `ldd` passed (the script exited 0).
A non-zero `xor` at order 12 is a finding: write it as Task 4 does (document, order, lengths) and number it.

- [ ] **Step 2: Copy the table and add the README row**

The row names the commit, and summarizes: the headline document `adass2010-figure1` at orders 8, 10 and 12, default and exhaustive, `c-pr` against `c-pin` and `rust` (the old search), in seconds, and the geometric mean of `c-pr`/`c-pin` over the default rows.

- [ ] **Step 3: Write the report**

Sections, in order: the question (does PR 124's `astAddRegion` give the center rule?); the method (the probe, the predicate oracle by order, the CDS center mode for the Circle documents, the XOR check, what is excluded and why, with the lists copied from the test); the result (rows compared per order, findings count); the timing table for the headline document and the geometric means, with a pointer to the perf file; the findings, each `### Finding N` with document, order, cells and centers, which side holds them, and the C reproducer in terms of `astAddRegion` calls; what stage 2 will do; the head validated (`cases::HEAD`) and the date.
One sentence per line.

- [ ] **Step 4: Commit**

```bash
git add docs/perf/<file>.tsv docs/perf/README.md docs/reports/2026-12-06-moc-boundary-descent-validation.md
SKIP=cargo-clippy git commit -m "Report the validation of PR 124's boundary descent"
```

The controller then sends the findings, in the report's numbered form, to the user for the C work.

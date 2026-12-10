# XmlChan STC-X Reader Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** XmlChan reads every STC-X (IVOA V1.20) document C reads, to the same Object, warnings and errors, gated by a corpus shared with C.

**Architecture:** Phase A (Tasks 1 to 3) extends the upstream corpus checker in the `reference/starlink-ast` submodule with an `ivoa` row kind and adds the existing STC-X test documents as rows; it is pushed and merged by the user before Phase B starts. Phase B (Tasks 4 to 11) moves the pin, mirrors the corpus, and ports C's 39 readers one function per C function into `channel/xmlchan/ivoa/`, dispatched by element name from the seam `make_object` already has; the Stc readers land last, which is when the corpus rows go green, and `teststc.c`, the hardening cases and the guide section follow.

**Tech Stack:** Rust 2024 (quick-xml 0.41 element tree already in `tree.rs`); C11 and CMake for the checker; the submodule's `build/` directory for C ctests.

**Spec:** `docs/superpowers/specs/2026-12-10-xmlchan-stcx-design.md` (and, for what it builds on, `docs/superpowers/specs/2026-12-09-xmlchan-design.md`).

## Global Constraints

- C-first: one Rust function per C function in `src/xmlchan.c`, named in snake_case after it, with C's control flow and a `// C: xmlchan.c:<range>` comment at pin bd21b6d2; no tolerance, threshold or fallback with no analogue in C (`CLAUDE.md`, "Stop signals").
- The one deliberate divergence: a usable element whose namespace URI contains `stc-v1.30` is refused with `ErrorCode::Badin` and the message `astRead(XmlChan): The document's namespace "<uri>" is STC-X 1.30; XmlChan reads only the V1.20 draft of STC-X.` before any reader runs, at Skip 0 and Skip 1.
- `StcxVersion` has exactly two variants, `V1_20` and `V1_30`; a URI containing `stc-v1.20`, `STCcoords/v1.20` or `STCregion/v1.20`, or any other URI containing `STC`, `stc`, `IVOA` or `ivoa`, is `V1_20`; one containing `stc-v1.30` is `V1_30`.
- `Report` ports with two severities: `Warning` adds, at level 1, `astRead(XmlChan): Warning whilst reading <article> <name> element: <msg>` where the article is `an` when the name starts with `AaEeIiOoUu` and `a` otherwise (C's `ANA`); `Failure`, and `Warning` with Strict set, raise `ErrorCode::Badin` `astRead(XmlChan): Failed to read <tag> element: <msg>` where `<tag>` is the opening tag `tree::tag_text` formats. C's `Report` tests Strict itself before calling `AddWarning`, so with Strict set a warning site fails whatever the ReportLevel; with Strict clear, `AddWarning` stores the text only when ReportLevel is at least 1.
- An `ivoa` corpus row: `xml/ivoa/<name>.xml` read once with the row's Skip, Strict and XmlFormat gives one Object whose default-Channel dump is `xml/ivoa/<name>.native` and whose warnings are `xml/ivoa/<name>.warnings` (one per line, `Warning_1` first, each followed by `\n`, the file present and empty when there are none), and the read after gives no Object and no error. `rejected` rows gain `strict=0|1`.
- Dumps compare with `common::corpus_text_eq` (identical on Linux x86_64, libm rounding on numeric tokens elsewhere); `.warnings` and `.error` files compare exactly.
- The fixture tree is one tree: `crates/starlink-ast/tests/fixtures/xml/` and `fixtures/programs/teststc/` are byte-identical copies of `reference/starlink-ast/ast_tester/fixtures/...` at the pin, never symlinks. `DIST_MANIFEST` ships `xml/` and `programs/` whole, so no test this plan adds carries the cutdown `ignore` marker.
- A C behavior a reader mirrors that is a defect or an oddity of C (an unused element accepted, a unit misread) is logged in `docs/issues/c-library-quirks.md` in the commit that mirrors it.
- Exclusion lists are named, per row, with a reason, and each has a companion test that fails when an excluded row starts passing (`XML_MESSAGE_EXCLUDED` in `test_xmlchan_corpus.rs` is the pattern). No skip modes.
- Submodule work: on `u/timj/xml-ivoa-corpus` from `origin/master`, fetched first; never touch `../ast`; British spelling in the submodule's prose, American in the port's; never push either repository.
- Every commit: `cargo fmt`, the conda `cargo-clippy clippy --workspace --all-targets -- -D warnings` (commit with `SKIP=cargo-clippy`; the two `unused dependency` manifest warnings are known), `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --all-features --no-deps`; message trailer `Generated with AI`, blank line, `Co-Authored-By: SLAC AI`.
- No `Mutex`, `RwLock`, `Arc` or allocation added to any Frame setter; the readers are a read path.
- C ctests in the submodule run from `reference/starlink-ast/build` with `LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ctest -R <pattern>`; rebuild with `cmake --build build -j` after a source change.

## Review Focus

- A V1.20 root whose child elements declare a `v1.30` sub-namespace: read as C reads it, by the root's version only. Pinned in Task 5.
- An STC-X 1.30 document at Skip 1: refused with the one message, not passed over as unusable. Pinned in Task 5.
- Strict set with ReportLevel 0: a warning site still fails with `Badin`, since C's `Report` tests Strict before `AddWarning` sees the level; with Strict clear and ReportLevel 0 it adds nothing. Pinned in Task 5.
- Two reads on one XmlChan: the second read, which finds no Object, leaves `warnings()` `None`, since every read clears the warnings. Pinned in Task 9.
- An `STCResourceProfile` with no `AstroCoordSystem`: `ErrorCode::Badin` with C's `StcMetadataReader` failure text, not a panic or a partial Stc. Pinned in Task 9.

---

## Phase A: the upstream corpus (submodule `reference/starlink-ast`)

Phase A runs in `/sdf/home/t/timj/WORK/starlink-astrs/reference/starlink-ast`. Before Task 1: `git fetch origin && git switch -c u/timj/xml-ivoa-corpus origin/master`. The user pushes the branch and opens the Starlink/ast PR; Phase B waits for its merge.

### Task 1: The `ivoa` row kind and the `strict` field, with the first row

**Files:**
- Modify: `ast_tester/check_xml_corpus.c` (header comment :10-45; `ERROR_CODES` :60-71; `Kind` :94; `Row` :102-107; `corpus_path` :222; `remove_other_kinds` :350; `read_options` :433; `check_rejected` :565 unchanged but for options; `corpus_row` :679-758; `main` :785-791)
- Modify: `ast_tester/fixtures/xml/README.md` (:13 syntax line; the `kind` and `skip` bullets at :16-17; the "files of a row" sections from :41; "Comparison" :53; "Regenerating" :99)
- Modify: `ast_tester/CMakeLists.txt:592-598` (the input of a row by kind)
- Create: `ast_tester/fixtures/xml/ivoa/teststc-eg1.xml` (a copy of `ast_tester/fixtures/programs/teststc/teststc_eg1`), `teststc-eg1.native` and `teststc-eg1.warnings` (captured)
- Modify: `ast_tester/fixtures/xml/corpus.txt` (one row)

**Interfaces:**
- Produces: the row syntax `<name> kind=object|rejected|wrapped|ivoa [skip=0|1] [strict=0|1] [format=native|quoted|ivoa] [n=<count>]`; the files `ivoa/<name>.xml`, `ivoa/<name>.native`, `ivoa/<name>.warnings`; `check_ivoa( const char *dir, const Row *row )`; `Row.strict`; `read_options` giving `Skip=%d[,Strict=1][,XmlFormat=%s]` with `Strict=1` present only when the row sets it, so existing rows' options are unchanged.

- [ ] **Step 1: Add the row and the document, and see the checker refuse the kind**

Copy `fixtures/programs/teststc/teststc_eg1` to `fixtures/xml/ivoa/teststc-eg1.xml`. Append to `fixtures/xml/corpus.txt`:

```text
teststc-eg1          kind=ivoa                    # teststc.c Example 1 and 1b: an STCResourceProfile with five warnings
```

Run: `cmake --build build -j && cd build && LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ./ast_tester/check_xml_corpus "$PWD/ast_tester/fixtures" teststc-eg1; cd ..`
Expected: exit 2, `corpus.txt gives the field "kind=ivoa", which is not one of kind=, skip=, format= or n=` (the staged fixtures are refreshed by the build).

- [ ] **Step 2: Add `KIND_IVOA`, `Row.strict`, the `ivoa/` path and the kind's files**

`Kind` gains `KIND_IVOA`; `Row` gains `int strict`; `corpus_row` parses `kind=ivoa` and `strict=0|1` (the field's error message names `strict=` among the fields); `corpus_path` puts `KIND_IVOA` under `ivoa/`; `remove_other_kinds` removes the `native` and `warnings` files of a name as another kind; `read_options` appends `,Strict=1` when `row->strict`.

- [ ] **Step 3: Write `check_ivoa`**

`static void check_ivoa( const char *dir, const Row *row )`, modeled on `check_wrapped` (:627-678): read `ivoa/<name>.xml`; with `writing`, `remove_other_kinds( dir, KIND_IVOA )`; open an XmlChan with `read_options`; `astRead` must give an Object (`fail` otherwise); dump it and `check_text( ..., KIND_IVOA, "native", 0 )`; build the warnings text from `astWarnings( ch )` (`Warning_1` to `Warning_<MapSize>`, each value then `\n`; empty text for a NULL KeyMap) and compare it with `ivoa/<name>.warnings` exactly, as `check_rejected` compares `.error`, capturing it with `--write`; a second `astRead` must give no Object and no error. `main` dispatches `KIND_IVOA` to it. Add the kind to the header comment's list of what is checked.

- [ ] **Step 4: Capture and check the row**

Run: `cmake --build build -j && cd build && LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ./ast_tester/check_xml_corpus --write "$PWD/../ast_tester/fixtures" teststc-eg1; cd ..`
Expected: `teststc-eg1: every expectation is met`; `fixtures/xml/ivoa/teststc-eg1.warnings` has five lines, the first `astRead(XmlChan): Warning whilst reading a Position2D element: contains more than one <Size> element. AST can only use the first`; `teststc-eg1.native` begins ` Begin StcResourceProfile`.

- [ ] **Step 5: CMake and README**

`CMakeLists.txt:592-598`: `elseif(_row MATCHES "kind=ivoa")` sets `_xml_input` to `xml/ivoa/${_xml_name}.xml`. README: the syntax line with `ivoa` and `[strict=0|1]`; a `strict` bullet; "The files of an `ivoa` row, in `ivoa/`:" naming the three files and what each is; under "Comparison", that the dump compares by the `compare_dumps.c` rule and `.warnings` exactly; under "Regenerating", that `--write` captures `.native` and `.warnings` of an `ivoa` row.

- [ ] **Step 6: Run the corpus ctests**

Run: `cmake -S . -B build >/dev/null && cmake --build build -j && cd build && LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ctest -R 'xml_corpus' --output-on-failure | tail -3; cd ..`
Expected: `100% tests passed`, with one more test than before, `xml_corpus_teststc-eg1`.

- [ ] **Step 7: Commit**

```bash
git add ast_tester/check_xml_corpus.c ast_tester/CMakeLists.txt ast_tester/fixtures/xml
git commit -m "Add the ivoa row kind to the XML corpus checker, with teststc's first document"
```

### Task 2: Rename the teststc documents to `.xml`

**Files:**
- Rename: `ast_tester/fixtures/programs/teststc/teststc_eg1` to `teststc_eg10` → `teststc_eg<N>.xml` (`git mv`)
- Modify: `ast_tester/teststc.c` (13 `puteg(` paths), `ast_tester/teststc.f` (11 `puteg(` paths)

- [ ] **Step 1: Rename and see teststc fail**

`git mv` the ten files. Run: `cmake --build build -j && cd build && LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ctest -R 'teststc' --output-on-failure | tail -3; cd ..`
Expected: `teststc_c` (and `teststc` if the Fortran test is built) fail with `Cannot open file`.

- [ ] **Step 2: Update the paths and see it pass**

Replace each `fixtures/programs/teststc/teststc_eg<N>` with `fixtures/programs/teststc/teststc_eg<N>.xml` in both sources. Run the same ctest command.
Expected: `100% tests passed`.

- [ ] **Step 3: Commit**

```bash
git add -A ast_tester/fixtures/programs/teststc ast_tester/teststc.c ast_tester/teststc.f
git commit -m "Give the teststc STC-X documents the .xml extension"
```

### Task 3: The remaining rows

**Files:**
- Create: `ast_tester/fixtures/xml/ivoa/teststc-eg2.xml` to `teststc-eg10.xml` (copies of the renamed documents), `ivoa/jniast-chandra.xml` and `ivoa/jniast-m81kpno.xml` (copies of `/sdf/home/t/timj/WORK/starjava/jniast/src/testcases/uk/ac/starlink/ast/ChandraSTCResource.xml` and `M81KPNO.xml`), `ivoa/corruptinput-stc.xml` (the lines of the `stc[]` array at `ast_tester/testcorruptinput.c:1360-1380`, one per line), `rejected/teststc-eg1-strict.xml` (a copy of eg1), `rejected/stc-long-unit.xml`, `rejected/stc-long-timescale.xml`, `rejected/stc-long-time.xml` (the three documents `testcorruptinput.c:1453-1500` builds: `corruptinput-stc.xml` with line 10, line 3 and the time text replaced as that code replaces them, 300 `x` characters each); every row's `.native`, `.warnings` or `.error` (captured)
- Modify: `ast_tester/fixtures/xml/corpus.txt`, `ast_tester/fixtures/xml/README.md` ("Notes on documents")

- [ ] **Step 1: Add the rows**

One `kind=ivoa` row per document above; `teststc-eg1-strict kind=rejected strict=1`; the three long-text documents `kind=rejected`. Each row's comment names its source (the teststc Example, jniast's `StcTest.java`, `testcorruptinput.c`). The README's note for `jniast-chandra` says it is `teststc-eg1` but for `crd:Timescale` written in that case, and what C does with it as the captured files show.

- [ ] **Step 2: Capture**

Run: `cd build && for n in $(awk '/kind=(ivoa|rejected)/ && /teststc-eg[0-9]|jniast|corruptinput|stc-long/ {print $1}' ../ast_tester/fixtures/xml/corpus.txt); do LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ./ast_tester/check_xml_corpus --write "$PWD/../ast_tester/fixtures" "$n" | tail -1; done; cd ..`
Expected: `every expectation is met` for each; `teststc-eg1-strict.error` is two lines, `AST__BADIN` then `astRead(XmlChan): Failed to read <Position2D ...> element: ...`; each `stc-long-*.error` names `AST__BADIN`. A document C refuses that was meant to read, or that crashes the checker, stops the task: report it rather than editing the document.

- [ ] **Step 3: Record the readers the rows reach**

Add to the README a list, from `grep -o '<[A-Za-z][A-Za-z0-9]*' ivoa/*.xml | sort -u`, of the STC-X element names the `ivoa` rows contain, and a sentence naming the readers whose element appears in no row (from that list: `Constraint`, `Convex`, `Coord3VecInterval`, `Ellipse`, `Intersection`, `Negation`, `Union`, `Sphere`, `PosAngle`, `Error2PA`, and the `AstronTime` forms other than `ISOTime` and `JDTime`), left for a later request for STC-X 1.33 support; the README cites no file in another repository.

- [ ] **Step 4: Run everything**

Run: `cmake -S . -B build >/dev/null && cmake --build build -j && cd build && LD_LIBRARY_PATH= LD_PRELOAD="$PWD/libast_pal.so.9:$PWD/libast_cminpack.so.9" ctest --output-on-failure | tail -3; cd ..`
Expected: `100% tests passed`, 16 more `xml_corpus_*` tests than at the end of Task 1 (12 `ivoa` rows and 4 `rejected`; 17 new rows in all with Task 1's).

- [ ] **Step 5: Commit**

```bash
git add ast_tester/fixtures/xml
git commit -m "Add the teststc, jniast and testcorruptinput STC-X documents to the XML corpus"
```

Phase A ends here: the user pushes `u/timj/xml-ivoa-corpus`, opens the PR, and merges it. Record the merge commit as `<MERGE>` for Phase B.

---

## Phase B: the port (branch `u/timj/xmlchan-stcx` from `main`)

Before Task 4: `git fetch origin && git switch -c u/timj/xmlchan-stcx origin/main` (the branch already exists from the design commit; rebase it onto `origin/main` if so).

### Task 4: Move the pin to the merge, mirror the fixtures, extend the corpus test with the rows pending

**Files:**
- Modify: `reference/starlink-ast` (submodule pointer to `<MERGE>`)
- Mirror: `crates/starlink-ast/tests/fixtures/xml/` and `crates/starlink-ast/tests/fixtures/programs/teststc/` from the submodule (the rename included)
- Modify: `crates/starlink-ast/tests/test_xmlchan_corpus.rs` (`Kind` :~60, `Row`, `rows()` :143-189, `chan_for` :197-205, `every_row_has_its_files_and_every_file_its_row` :225-259, `every_rejected_document_fails_as_c_fails` :275-299, the module doc :3-40)
- Modify: `PLAN.md` §8 (a "Done: sync to `<MERGE>`" record above the bd21b6d2 one, in that record's form), the 42 `docs/audits/mapmerge/*.md` pin lines and `REPAIRED` in `crates/starlink-ast/tests/test_audit_citations.rs:23` (by hand; `reanchor-citations` does not rewrite them), `crates/starlink-ast/src/guide/README.md` (the "Between `bd21b6d2` and `<MERGE>` `sun_master.tex` did not change." line, after checking with `git -C reference/starlink-ast diff bd21b6d2..<MERGE> --stat -- sun_master.tex src/`)

**Interfaces:**
- Produces: `Kind::Ivoa`; `Row { strict: bool }`; `XML_IVOA_PENDING: &[(&str, &str)]` (row name, reason) covering every `ivoa` row and the four new `rejected` rows; `ivoa_dir()`; `fn every_ivoa_document_reads_to_its_dump_and_warnings()` skipping pending rows; `fn pending_ivoa_rows_still_fail()`.

- [ ] **Step 1: Move the pin and mirror**

`git -C reference/starlink-ast fetch origin && git -C reference/starlink-ast checkout <MERGE>`; `rsync -a --delete reference/starlink-ast/ast_tester/fixtures/xml/ crates/starlink-ast/tests/fixtures/xml/` and the same for `fixtures/programs/teststc/`.
Run: `diff -r reference/starlink-ast/ast_tester/fixtures/xml crates/starlink-ast/tests/fixtures/xml && diff -r reference/starlink-ast/ast_tester/fixtures/programs/teststc crates/starlink-ast/tests/fixtures/programs/teststc && echo same`
Expected: `same`.

- [ ] **Step 2: See the corpus test reject the new kind**

Run: `cargo test -p starlink-ast --test serial test_xmlchan_corpus:: 2>&1 | grep -E 'panicked|test result'`
Expected: panics `teststc-eg1: kind "ivoa"` and `teststc-eg1-strict: field "strict=1"`.

- [ ] **Step 3: Parse the kind and the field; extend the files test**

`Kind::Ivoa`; `Row.strict`; `chan_for` calls `set_strict(true)` when set; the files test expects, for an `ivoa` row, `{name}.xml`, `{name}.native` and `{name}.warnings` in `ivoa/`, and asserts `file_names(&dir.join("ivoa"))` equals that set.

- [ ] **Step 4: The pending list and the two new tests**

```rust
/// The rows of `corpus.txt` whose readers are not ported yet, with the reason;
/// `pending_ivoa_rows_still_fail` fails when one starts passing.
pub const XML_IVOA_PENDING: &[(&str, &str)] = &[
    ("teststc-eg1", "the STC-X readers land in Task 9 of 2026-12-10-xmlchan-stcx.md"),
    // ... every ivoa row, and the rejected rows teststc-eg1-strict, stc-long-unit,
    // stc-long-timescale and stc-long-time
];
```

`every_ivoa_document_reads_to_its_dump_and_warnings`: for each `ivoa` row not pending, `chan_for(&row, &xml)`, `dump_read` the first read and `assert_corpus_text` against `.native`; the warnings `chan.warnings()` as `Warning_1..n` values joined with `\n` and a trailing `\n` (or `""` for `None`) `assert_eq!` to `.warnings`; the second `read()` is `Ok(None)`. `every_rejected_document_fails_as_c_fails` skips pending rows. `pending_ivoa_rows_still_fail`: each pending `ivoa` row's read is `Err` or its dump differs from `.native`; each pending `rejected` row's `error_text` differs from its `.error`.

- [ ] **Step 5: Run the corpus tests and the meta program**

Run: `cargo test -p starlink-ast --test serial test_xmlchan_corpus:: 2>&1 | grep 'test result' && cargo test -p starlink-ast --test meta 2>&1 | grep 'test result'`
Expected: both `ok`; the pin-line and fixture-mirror checks in `meta` pass once the audit pin lines, `REPAIRED` and the guide README line name `<MERGE>`.

- [ ] **Step 6: Freshness scripts and the PLAN record**

Run `tools/oracle_fixtures/check_c_headers_fresh.sh`, `check_probes_fresh.sh` (its `--write` rewrites `hardening_probe`'s pin line, the one probe whose pin line moves; floating-point captures are never rewritten on Linux) and `check_corpus_fresh.sh` as PLAN.md §8's bd21b6d2 record did, and write the `<MERGE>` record in its form (the range's commits, verdicts, what the port did). If the range changes `src/xmlchan.c` (a C fix from Phase A), shift the `// C: xmlchan.c:` citations in `crates/starlink-ast/src/channel/xmlchan/` by a line map as that record describes, and port the fix.

- [ ] **Step 7: Commit**

```bash
git add reference/starlink-ast crates/starlink-ast/tests PLAN.md docs/audits crates/starlink-ast/src/guide/README.md
SKIP=cargo-clippy git commit -m "Move the pin to <MERGE> and mirror the IVOA corpus rows, pending their readers"
```

### Task 5: The IVOA dispatch, version, `report`, `add_warning` and the element-tree queries

**Files:**
- Create: `crates/starlink-ast/src/channel/xmlchan/ivoa/mod.rs`
- Modify: `crates/starlink-ast/src/channel/xmlchan/mod.rs` (:586-625 `read_object` and `make_object`; the module docs :26-34, :140-148, :195-200), `crates/starlink-ast/src/channel/xmlchan/read.rs:77-81` (`is_ivoa_namespace` moves to `ivoa::find_ivoa_class`'s use or stays and is called by it), `crates/starlink-ast/src/channel/xmlchan/tree.rs` (`XmlElement` methods), `crates/starlink-ast/src/channel/base.rs` (`add_warning`), `crates/starlink-ast/src/channel/stcschan/mod.rs:427-440` (calls the base)
- Test: `crates/starlink-ast/tests/test_xmlchan.rs` (a new `ivoa` module)

**Interfaces:**
- Produces, `pub(crate)` in `ivoa/mod.rs`:
  - `enum StcxVersion { V1_20, V1_30 }`; `fn stcx_version(uri: &str) -> Option<StcxVersion>` (`None` when the URI is not IVOA by C's four substrings).
  - `type Reader = fn(&mut XmlChan, &XmlElement) -> AstResult<AnyObject>`; `struct IvoaClass { is_ivoa: bool, version: Option<StcxVersion>, reader: Option<Reader> }`; `fn find_ivoa_class(elem: &XmlElement) -> IvoaClass` (C :4250-4374; the nine names of the design's "Background"; readers are `todo!()`-free stubs returning `Err(AstError::new(ErrorCode::Inter, ...))` until their tasks, each stub replaced by its task).
  - `enum Severity { Warning, Failure }`; `impl XmlChan { pub(crate) fn report(&mut self, elem: &XmlElement, severity: Severity, msg: &str) -> AstResult<()> }` (C :9017-9076).
  - `struct IvoaScan { ... }` and `fn scan_ivoa_element(chan: &mut XmlChan, elem: &XmlElement, names: &[&str], min: &[usize], max: &[usize]) -> AstResult<IvoaScan>` (C `ScanIVOAElement` :9077-9280, owned, no `FreeIVOAScan`).
  - Helpers, each a free function with C's signature translated: `find_element`, `find_attribute`, `find_string`, `attr_value_d`, `attr_value_i`, `attr_value_b`, `elem_value_d`, `elem_list_d`, `fill_and_lims` (C lines in the design's "Background"); case-blind comparisons use `eq_ignore_ascii_case` where C uses `Ustrcmp`, with a comment.
  - On `XmlElement` in `tree.rs`: the existing `tag()` (the opening tag, for `report`) made `pub(crate)`, `fn attribute(&self, name: &str) -> Option<&str>`, `fn child_elements(&self) -> impl Iterator<Item = &XmlElement>`, `fn text(&self) -> String` (the concatenated character data and CDATA, as `astXmlGetValue` with `report` 0 returns it), `fn nitem(&self) -> usize`, `fn item(&self, i: usize) -> &XmlItem`.
  - `ChannelBase::add_warning(&mut self, class: &str, level: i32, msg: &str, method: &str) -> AstResult<()>` (C channel.c `AddWarning` :470-530, without the NULL reset, which `Channel::read` already does by `warnings.clear()`); StcsChan's `add_warning` calls it with `"StcsChan"`.

- [ ] **Step 1: Write the failing tests**

In `test_xmlchan.rs`, module `ivoa`, using the public API only (documents as inline strings; `XmlChan::from_string`):

```rust
#[test]
fn a_v1_30_document_is_refused_with_one_message_at_skip_0_and_1() {
    // teststc_eg4.xml with its default namespace replaced by
    // http://www.ivoa.net/xml/STC/stc-v1.30.xsd, read at Skip 0 and Skip 1.
    // Both: Err with code Badin and message
    // r#"astRead(XmlChan): The document's namespace "http://www.ivoa.net/xml/STC/stc-v1.30.xsd" is STC-X 1.30; XmlChan reads only the V1.20 draft of STC-X."#
}
#[test]
fn a_v1_20_root_with_a_v1_30_child_namespace_is_read_by_the_root_version() {
    // teststc_eg4.xml with xmlns:reg changed to .../STCregion/v1.30: the read
    // does not fail with the 1.30 message (it fails with Inter until Task 9
    // and reads to an Stc after; assert the message is not the 1.30 one).
}
#[test]
fn a_native_document_read_as_ivoa_is_still_an_internal_error() {
    // XmlFormat::Ivoa set, a <Frame> document: Err Inter, the existing message.
}
```

And, since `report` and the helpers are `pub(crate)`, their tests go in `ivoa/mod.rs`'s `#[cfg(test)] mod tests`:

```rust
#[test] fn stcx_version_of_the_three_v1_20_uris_and_the_loose_match()  // all V1_20
#[test] fn stcx_version_of_the_v1_30_schema()                             // V1_30
#[test] fn stcx_version_of_the_ast_namespace_is_none()
#[test] fn find_ivoa_class_names_the_nine_readers_and_no_other()
#[test] fn report_warning_adds_the_text_with_the_article()
    // <Position2D> -> "astRead(XmlChan): Warning whilst reading a Position2D element: msg"
    // <Error2> -> "... an Error2 element: msg"
#[test] fn report_warning_with_strict_fails_with_the_opening_tag()
    // Err Badin "astRead(XmlChan): Failed to read <Position2D unit=\"deg\"> element: msg"
#[test] fn report_failure_fails_whether_or_not_strict()
#[test] fn report_warning_at_report_level_0_adds_nothing_but_still_fails_when_strict()
#[test] fn scan_finds_a_second_size_and_warns_as_c_does()
    // the Position2D fragment of teststc_eg1 with its two <Size> elements:
    // warning text "astRead(XmlChan): Warning whilst reading a Position2D element: contains more than one <Size> element. AST can only use the first"
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p starlink-ast --test serial test_xmlchan::ivoa:: 2>&1 | grep -E 'test result|error\[' ; cargo test -p starlink-ast --lib channel::xmlchan::ivoa 2>&1 | grep -E 'test result|error\['`
Expected: compile errors naming `ivoa`.

- [ ] **Step 3: Implement**

`ivoa/mod.rs` as the Interfaces say. In `mod.rs:586-625`: the `usable` closure becomes C's `IsUsable` IVOA branch through `find_ivoa_class` (usable when `reader.is_some()`; `format_default = Ivoa` when `is_ivoa`); `make_object`'s IVOA branch: `V1_30` → the refusal; `reader` → `reader(self, elem)` and no leftover report; none → the existing `Inter` text. The module docs :26-34, :140-148 and :195-200 are rewritten in Task 11, not here; add one line to :195-200 saying the readers are landing task by task.

- [ ] **Step 4: Run the tests and the whole serial program**

Run: `cargo test -p starlink-ast --lib channel::xmlchan::ivoa 2>&1 | grep 'test result' && cargo test -p starlink-ast --test serial 2>&1 | grep 'test result' && cargo test -p starlink-ast --test regions test_stcschan:: 2>&1 | grep 'test result'`
Expected: all `ok` (the StcsChan tests prove the `add_warning` move).

- [ ] **Step 5: Commit**

```bash
git add crates/starlink-ast/src/channel crates/starlink-ast/tests/test_xmlchan.rs
SKIP=cargo-clippy git commit -m "Dispatch IVOA elements by name and version, with Report and the STC-X helpers"
```

### Task 6: The Frame readers

**Files:**
- Create: `crates/starlink-ast/src/channel/xmlchan/ivoa/frames.rs`
- Modify: `crates/starlink-ast/src/channel/xmlchan/ivoa/mod.rs` (the stubs of `AstroCoordSystem`, `TimeFrame`, `SpaceFrame`, `SpectralFrame`, `RedshiftFrame` replaced)

**Interfaces:**
- Consumes: Task 5's helpers, `report`, `scan_ivoa_element`.
- Produces, `pub(crate)` in `frames.rs`, each `(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<...>` with the return C's: `astro_coord_system_reader -> DynFrame` (C :1769-1922), `time_frame_reader -> TimeFrame` (:11107-11199), `space_frame_reader -> SkyFrame` (:9498-9700), `spectral_frame_reader -> SpecFrame` (:10122-10232), `redshift_frame_reader -> SpecFrame` (:8101-8255), `time_scale_reader -> TimeScale` (:11634-11727), `observatory_location_reader` (:5831-6030, returning what C's out-parameters carry), `spec_sys` (:9701-9800), `redshift_sys` (:8701-8806). The five top-level ones also wrap their Frame in `AnyObject` for the `Reader` table.

- [ ] **Step 1: Write the failing tests**

In `ivoa/frames.rs`'s `#[cfg(test)] mod tests`, fragments cut from `tests/fixtures/xml/ivoa/*.xml` (read at test time from the fixture file, the fragment located by its element name, never `include_str!`), expected values read off the Frame part of the row's `.native` file, cited by row and line in each test's comment:

```rust
#[test] fn eg1_time_frame_is_tt()                 // TimeFrame TimeScale TT
#[test] fn eg1_space_frame_is_icrs_spherical()    // SkyFrame System ICRS, 2 axes
#[test] fn eg2_space_frame_is_fk4_with_its_equinox()
#[test] fn eg1_spectral_frame_system_and_unit()   // from <SpectralFrame> and SpecSys
#[test] fn eg2_redshift_frame_doppler_definition() // RedshiftSys from <DopplerDefinition>
#[test] fn m81_observatory_location_sets_the_observer()
#[test] fn eg1_astro_coord_system_is_the_4_axis_cmpframe() // Domain/Title per axis as the .native shows
#[test] fn a_time_frame_with_a_300_character_time_scale_fails_as_badin() // from stc-long-timescale
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p starlink-ast --lib channel::xmlchan::ivoa::frames 2>&1 | grep -E 'test result|error\['`
Expected: compile errors.

- [ ] **Step 3: Port the nine functions**

One per C function, C's order of operations, every `Report( this, elem, FAILURE|WARNING, ... )` as `chan.report(elem, Severity::..., ...)?` with C's text.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p starlink-ast --lib channel::xmlchan::ivoa 2>&1 | grep 'test result'`
Expected: `ok`.

```bash
git add crates/starlink-ast/src/channel/xmlchan/ivoa
SKIP=cargo-clippy git commit -m "Read STC-X AstroCoordSystem and its Time, Space, Spectral and Redshift frames"
```

### Task 7: The Region readers and `AstroCoordArea`

**Files:**
- Create: `crates/starlink-ast/src/channel/xmlchan/ivoa/regions.rs`

**Interfaces:**
- Consumes: Tasks 5 and 6.
- Produces, `pub(crate)` in `regions.rs`, each `(chan, elem, frm: &dyn Frame, ...) -> AstResult<DynRegion>` with C's extra parameters: `astro_coord_area_reader` (C :562-1275), `region_reader` (:8807-8899), `stc_region_reader` (:10948-11025), `all_sky_reader` (:498-561), `box_reader` (:2511-2689), `circle_reader` (:2690-2840), `constraint_reader` (:2908-3004), `convex_reader` (:3005-3127), `coord2vec_interval_reader` (:3128-3280), `coord3vec_interval_reader` (:3281-3407), `coord_scalar_interval_reader` (:3408-3524), `ellipse_reader` (:3736-3901), `intersection_reader` (:5124-5216), `negation_reader` (:5665-5746), `polygon_reader` (:6197-6449), `vertex_reader` (:12066-12155), `position_interval_reader` (:6936-7047), `sphere_reader` (:10388-10546), `union_reader` (:11728-11820), `time_interval_reader` (:11200-11302), `spectral_interval_reader` (:10233-10387), `redshift_interval_reader` (:8256-8393).

- [ ] **Step 1: Write the failing tests**

Fragments from the corpus rows for the gated readers, expected classes and bounds from the `.native` of the row (cited); for the ungated readers, a fragment written from the C reader's own element names, asserting the Region's class and `naxes` and the bounds the C arithmetic gives, with a comment saying the values are derived from C, not captured:

```rust
#[test] fn eg1_astro_coord_area_is_a_prism_with_the_native_bounds()
#[test] fn eg1_time_interval_bounds()
#[test] fn eg1_spectral_interval_bounds()
#[test] fn m81_position_interval_and_coord2vec_interval()
#[test] fn eg2_redshift_interval()
#[test] fn a_circle_from_the_row_that_holds_one()      // the row with <Center> and <Radius>
#[test] fn a_coord_scalar_interval_from_eg5()
#[test] fn eg10_box_center_and_size()                 // the row holding <Box>
#[test] fn a_polygon_from_the_row_that_holds_one()   // <Polygon> with its <Vertex> elements
#[test] fn an_all_sky_from_the_row_that_holds_one()  // <AllSky>
#[test] fn ungated_ellipse()
#[test] fn ungated_sphere()
#[test] fn ungated_convex_with_one_constraint()
#[test] fn ungated_union_intersection_negation_nest()
#[test] fn ungated_coord3vec_interval()
```

- [ ] **Step 2: Run to see them fail; Step 3: port the 22 functions; Step 4: run and commit**

Run: `cargo test -p starlink-ast --lib channel::xmlchan::ivoa 2>&1 | grep 'test result'`
Expected: `ok`.

```bash
git add crates/starlink-ast/src/channel/xmlchan/ivoa
SKIP=cargo-clippy git commit -m "Read STC-X Regions and AstroCoordArea"
```

### Task 8: `AstroCoords` and the value readers

**Files:**
- Create: `crates/starlink-ast/src/channel/xmlchan/ivoa/coords.rs`

**Interfaces:**
- Consumes: Tasks 5 to 7.
- Produces, `pub(crate)` in `coords.rs`: `astro_coords_reader` (C :1276-1768, returning the KeyMap and the four ancillary Regions C fills through its out-parameters), `position2d_reader` (:6542-6935), `pos_angle_reader` (:6450-6541), `error2pa_reader` (:3902-3983), `spectral_reader` (:9801-10121), `redshift_reader` (:8394-8700), `time_reader` (:11303-11633), `astron_time_reader` (:1923-2248), `make_mjd` (:5444-5515), `make_pos2d` (:5516-5664), `re_centre_anc` (:7870-8100). The KeyMap keys are those `regions/stc.rs` defines.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn eg1_astro_coords_keymap_has_the_axis_names_and_ancillary_regions()
    // keys and values from teststc-eg1.native's AstroCoords KeyMap
#[test] fn eg1_position2d_with_two_sizes_uses_the_first_and_warns()
#[test] fn eg1_time_iso_to_mjd()                 // ISOTime -> the MJD the .native shows
#[test] fn a_jd_time_from_the_row_that_holds_one()        // <JDTime>
#[test] fn ungated_astron_time_mjd_and_offset_forms()     // values derived from C
#[test] fn eg2_redshift_value()                           // <Redshift> in eg2/eg3
#[test] fn eg1_spectral_value_with_unit()                 // <Spectral>
#[test] fn a_time_of_300_characters_fails_as_badin()      // stc-long-time
#[test] fn a_spectral_unit_of_300_characters_fails_as_badin() // stc-long-unit
```

- [ ] **Step 2: Run to see them fail; Step 3: port the eleven functions; Step 4: run and commit**

```bash
git add crates/starlink-ast/src/channel/xmlchan/ivoa
SKIP=cargo-clippy git commit -m "Read STC-X AstroCoords and their position, time, spectral and redshift values"
```

### Task 9: The Stc readers, the gate goes green

**Files:**
- Create: `crates/starlink-ast/src/channel/xmlchan/ivoa/stc.rs`
- Modify: `crates/starlink-ast/src/regions/stc.rs` (`StcBuilder`), `crates/starlink-ast/src/channel/xmlchan/ivoa/mod.rs` (the last stubs replaced), `crates/starlink-ast/tests/test_xmlchan_corpus.rs` (`XML_IVOA_PENDING` emptied; `XML_IVOA_EXCLUDED` and `IVOA_READERS_UNGATED` added), `crates/starlink-ast/tests/test_xmlchan.rs`

**Interfaces:**
- Produces: `stc_metadata_reader` (C :10547-10947) and `obs_data_location_reader` (:5747-5830) in `stc.rs`; `StcBuilder::obs(mut self, obs: PointList) -> Self` (the port of `astStcSetObs`), `#[doc(alias = "astStcSetObs")]` with its ledger row in `docs/audits/c-docs/ledger.tsv`; in the corpus test, `XML_IVOA_EXCLUDED: &[(&str, &str)]` (empty) with `excluded_ivoa_rows_still_differ`, `IVOA_READERS_GATED: &[(&str, &str)]` (reader, element name) and `IVOA_READERS_UNGATED: &[(&str, &str, &str)]` (reader, element name, the document that would expose it), together naming all 39 readers once, with `ungated_readers_have_no_document_and_gated_readers_have_one`.

- [ ] **Step 1: Empty the pending list and write the gate tests**

`XML_IVOA_PENDING` becomes empty (keep the constant and its companion, which then checks nothing, as `XML_EXACT_EXCLUDED` does). Add:

```rust
#[test]
fn ungated_readers_have_no_document_and_gated_readers_have_one() {
    // Every element name of IVOA_READERS_UNGATED appears in no ivoa/*.xml;
    // every element name of IVOA_READERS_GATED (the design's list of the
    // readers the rows reach, keyed by element name) appears in at least one.
    // A text-level proxy: each STC-X element name reaches one reader.
}
```

In `test_xmlchan.rs::ivoa`:

```rust
#[test] fn a_second_read_on_the_channel_leaves_no_warnings()
    // teststc-eg1.xml: first read gives the Stc and five warnings; the second read is Ok(None) and warnings() is None
#[test] fn an_stc_resource_profile_without_an_astro_coord_system_fails_as_c_fails()
    // the FAILURE text of StcMetadataReader at that site, verbatim from C
```

- [ ] **Step 2: Run to see the corpus rows fail**

Run: `cargo test -p starlink-ast --test serial test_xmlchan_corpus:: 2>&1 | grep -E 'FAILED|test result'`
Expected: `every_ivoa_document_reads_to_its_dump_and_warnings` and `every_rejected_document_fails_as_c_fails` fail with `Inter`.

- [ ] **Step 3: Port the two readers and the builder setter; wire the table**

- [ ] **Step 4: Run the gate**

Run: `cargo test -p starlink-ast --test serial 2>&1 | grep -E 'FAILED|test result'`
Expected: `ok`, every corpus row passing, no exclusion.

- [ ] **Step 5: Commit**

```bash
git add crates/starlink-ast docs/audits/c-docs/ledger.tsv
SKIP=cargo-clippy git commit -m "Read STC-X documents into Stc Regions and hold them to the IVOA corpus"
```

### Task 10: Port `teststc.c` and the STC-X hardening cases

**Files:**
- Create: `crates/starlink-ast/tests/test_stc.rs`
- Modify: `crates/starlink-ast/tests/regions/main.rs` (add the module), `crates/starlink-ast/tests/test_corruptinput.rs` (:20-30 header note; four tests after `stcs_digits` :571), `PLAN.md:1077` (the `teststc.c` tracker row)

**Interfaces:**
- Consumes: the public API only: `XmlChan::from_string`, `ChannelConfig::set_strict`, the `Channel` trait's `warnings()`, `Stc<K>` accessors (`get_stc_region`, `get_stc_n_coord`, `get_stc_coord`), `Region` methods (`simplify`, `negate`, `get_region_bounds`, `overlap`), `from_native_string` / `native_dump`.

- [ ] **Step 1: Write `test_stc.rs`**

The header comment names the C ancestor `ast_tester/teststc.c` and the divergences. One test per C part: `example1`, `example1b`, `example2`, `example3`, `example4`, `example5`, `misc`, each porting every `stopit` check of its C function (`Example1` :263-672 has 104, `Example1b` :676-722 6, `Example2` :726-897 31, `Example3` :901-1096 39, `Example4` :1100-1264 29, `Example5` :1268-1408 37, `misc` :186-259 12; 258 in all) as an assertion with C's tolerance where C has one (`1.0e-7` on `TimeOrigin`, `1.0e-6` on the bound). `checkdump` ports as: dump, read back, dump again, equal, else `overlap == 5`. Documents are read from `tests/fixtures/programs/teststc/teststc_eg<N>.xml` at run time, with no cutdown marker, since `programs/` is distributed.

- [ ] **Step 2: Add the hardening tests**

In `test_corruptinput.rs`, after `stcs_digits`: `stc_document_reads` (the `corruptinput-stc` text, from the fixture `xml/ivoa/corruptinput-stc.xml`, reads to an Stc), `stc_long_spectral_unit`, `stc_long_time_scale`, `stc_long_time` (each `expect(result, ErrorCode::Badin, &[...])` with the message start C gives, from the corpus `.error` files), and the header note at :24-26 updated.

- [ ] **Step 3: Run**

Run: `cargo test -p starlink-ast --test regions test_stc:: 2>&1 | grep 'test result' && cargo test -p starlink-ast --test serial test_corruptinput:: 2>&1 | grep 'test result'`
Expected: `ok`, 7 and 4 more tests than before.

- [ ] **Step 4: Tracker and commit**

`PLAN.md:1077`: `| teststc.c | crates/starlink-ast/tests/test_stc.rs | ported 2026-..., all 258 checks ... |`.

```bash
git add crates/starlink-ast/tests PLAN.md
SKIP=cargo-clippy git commit -m "Port teststc and the STC-X hardening cases"
```

### Task 11: Documentation

**Files:**
- Modify: `crates/starlink-ast/src/guide/channels.md` (a new `## Reading IVOA Space-Time-Coordinates XML (STC-X) Descriptions` section after the XmlChan section, before :674), `crates/starlink-ast/src/guide/README.md:226`, `crates/starlink-ast/src/channel/xmlchan/mod.rs` (:26-34, :140-148, :195-200 and the `Channel::read` doc :~650), `CHANGELOG.md` (Unreleased, Added and Changed), `PLAN.md` (§6 row for the IVOA corpus; the port's divergences list gains the 1.30 refusal), `docs/superpowers/specs/2026-12-10-xmlchan-stcx-design.md` (a Revision line after the implementation, as the first design has)

- [ ] **Step 1: The guide section**

Port `sun_master.tex:15402-15423` in the port's words: read-only; the four Stc classes; a V1.20 document; the 1.30 refusal as the port's difference; a doctest reading `teststc_eg10.xml`'s text inline (18 lines) to an `StcSearchLocation` or whichever class it is. README row 226 → `guide::channels#reading-ivoa-space-time-coordinates-xml-stc-x-descriptions`.

- [ ] **Step 2: Rustdoc, CHANGELOG, PLAN**

`mod.rs`: `XmlFormat::Ivoa` is read; "What is not supported" loses its IVOA paragraph and gains "STC-X 1.30 and later" with the refusal; "Differences from the C library" gains the refusal; the `// The IVOA (STC-X) readers are not ported` comment goes. `Channel::read`'s `# Errors` names `Badin` for a 1.30 document and for a document a reader refuses, and drops the `Inter` line for the IVOA format except for an element with no reader. CHANGELOG: Added, `XmlChan` reads STC-X; Changed, a 1.30 document is refused. PLAN §6: `| IVOA corpus (test_xmlchan_corpus.rs) | 13 + 4 | 0 | XML_IVOA_EXCLUDED empty ... |`.

- [ ] **Step 3: Gates**

Run: `cargo fmt --all -- --check && RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --all-features --no-deps 2>&1 | tail -1 && cargo test -p starlink-ast --test meta 2>&1 | grep 'test result' && cargo test -p starlink-ast --doc 2>&1 | grep 'test result'`
Expected: clean, `ok`, `ok` (the guide gates count no dropped XmlChan row; the c-docs audit has its `astStcSetObs` row).

- [ ] **Step 4: Commit**

```bash
git add crates/starlink-ast/src CHANGELOG.md PLAN.md docs/superpowers/specs
SKIP=cargo-clippy git commit -m "Document XmlChan's STC-X reading"
```

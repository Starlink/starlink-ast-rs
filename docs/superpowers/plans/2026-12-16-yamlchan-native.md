# YamlChan NATIVE Encoding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A YamlChan in the NATIVE encoding writes any AST Object as YAML and reads it back, matching the C library built with libyaml, with C's own behavior over every Native fixture established first by a new C test.

**Architecture:** The writer renders the `Node` tree a class's `to_node` gives into YAML events through the existing emission layer; the reader converts the YAML value tree the existing reading layer builds into a `Node` tree and calls `from_node`.
No per-class code and no change to `Node`.
A C round-trip test and a small C capture are the oracles; a Rust round trip over every Native fixture gives the breadth.

**Tech Stack:** Rust 2024, `libyaml-safer` =0.3.0 (already a dependency), the C reference in `reference/starlink-ast` (branch `u/timj/yaml-corpus`, CMake build in `reference/starlink-ast/build`, libyaml).

**Spec:** `docs/superpowers/specs/2026-12-16-yamlchan-native-design.md`, under `docs/superpowers/specs/2026-12-11-yamlchan-design.md`.
C citations are `reference/starlink-ast/src/yamlchan.c` at pin `a58d9e63`; a task that moves the pin re-anchors them as the pin-move protocol of `CLAUDE.md` requires.

## Global Constraints

- Match C byte for byte on output and Object for Object on input; "no heuristics", no tolerance or threshold with no analogue in the C source.
- "No skip mode": a case that cannot be compared goes in a named exclusion list with a per-case reason and a companion test that fails when it starts passing, counted in `PLAN.md` §6; data-driven tests hard-fail and assert their exact counts.
- A round-trip exclusion is allowed only where C's own round-trip test fails the same fixture for the same reason and the maintainer has chosen not to fix it; "the aim is an empty list".
- `Node` gains nothing; no per-class code; no second tree type on the write side.
- `write` does not mutate the Object.
- C branch `u/timj/yaml-corpus`: commits are only added (no amend, rebase or force), each behavior change has a test in `ast_tester/` and a news fragment, C files use British English, nothing is pushed.
- The C test adds no fixture and must not grow the distribution tarball.
- The ASDF reader's reading of a quoted number as a number is not changed.
- Port-only captures live in their own directory, not under `tests/fixtures/`; a test reading an undistributed fixture carries `#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]`.
- Every source file opens with the two AURA header lines; comments and docs describe the code, not its history; rendered Rust docs carry no C file or line citations (keep them in `//` comments).
- Prose documents: one sentence per line, American English.
- Commits end with the session's attribution lines; fixups use `git commit --fixup`; never push.
- One cargo command at a time, in the repository's own `target`; do not run `ast-bench compare`.
- Gates for every Rust task: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (also with `--all-features`), `RUSTDOCFLAGS="-D warnings" cargo doc -p starlink-ast --no-deps`, `cargo test -p starlink-ast --no-fail-fast`.

## Review Focus

- A string item whose text looks like a number, a boolean or a YAML null (`1.0`, `0x10`, `true`, `~`, empty) must come back as the same text: Task 1 (C test and capture case), Task 4 (`strings_that_look_typed_keep_their_text`).
- A finite double must come back with the same bits, including `AST__BAD` and the largest and smallest magnitudes, as in C; a negative zero is written as zero and an infinity is written but refused on reading, as in a Native dump: Task 2 capture cases, Task 5 round trip.
- A NATIVE document read with `YamlEncoding` unset, and an ASDF document read with `YamlEncoding=NATIVE`, must give C's result (the default from the tags; no Object and C's error or none): Task 4 (`encoding_selects_what_is_read`).
- A document holding something before the Object (a scalar, a sequence, an untagged mapping) or two Objects must read as C reads it, not fail: Task 2 hand-written documents, Task 4.
- An Object nested to the Native reader's limit must write and read back, and one level more must fail with the reader's limit error, not a stack overflow: Task 5 (`test_nesting_limits.rs`).

---

### Task 1: The C round-trip test

**Files:**
- Create: `reference/starlink-ast/ast_tester/testchanroundtrip.c`
- Modify: `reference/starlink-ast/ast_tester/CMakeLists.txt`, `reference/starlink-ast/ast_tester/Makefile.am` (register the test as `testyamlchan` and `testxmlchan_c` are registered)
- Modify (only if the test shows a defect): `reference/starlink-ast/src/yamlchan.c`, `reference/starlink-ast/src/xmlchan.c`, news fragments
- Modify: the superproject's submodule pin, `docs/issues/c-library-quirks.md`, `docs/issues/2026-12-13-yamlchan-c-fixes.md`

**Interfaces:**
- Produces: a C test program run by `ctest -R chanroundtrip`, and a written list (in the task report) of every fixture, per channel, that C fails to round-trip, with the cause of each.
  Later tasks treat that list as the only permitted source of round-trip exclusions.

- [ ] **Step 1: Write the test.**
  `testchanroundtrip.c` takes the `ast_tester` source directory from the environment or a compile definition, as the existing tests locate their data, and walks it for every `*.map`, `*.simp` and `*.ast` file (1072 at this pin).
  For each file it reads every Object with a plain `astChannel`; for each Object and for each of two channels (an `astXmlChan` with `XmlFormat=NATIVE`, an `astYamlChan` with `YamlEncoding=NATIVE`) it writes the Object to an in-memory sink, reads it back from that text with a fresh channel of the same kind, dumps both Objects through a plain `astChannel` to strings, and compares the two dumps exactly.
  An Object the plain Channel cannot read is counted as unread, not as a failure.
  The test prints one line per failure (file, Object index, channel, first differing dump line of each side) and fails if any failure is not in a table of expected failures in the source, or if an expected failure passes; it asserts the number of files found and Objects compared.
  The YamlChan half is skipped at run time when AST has no YAML backend, as `testyamlchan.c` does.
  The fixtures are read from the source tree, so the test is registered only where that tree exists and is not added to the tarball's file list; say in the CMake comment why.

- [ ] **Step 2: Build and run it against the unmodified library.**
  Run: `cmake --build reference/starlink-ast/build && ctest --test-dir reference/starlink-ast/build -R chanroundtrip --output-on-failure`
  Expected: a list of failures, or none. Record the full list in the task report before changing anything.

- [ ] **Step 3: Classify every failure.**
  For each: a crash or memory error; a loss in the YamlChan writer; a loss in the YamlChan reader; the same in XmlChan; or a difference that is not a loss (say exactly what).
  Run the test under the ASan build recipe of `tools/oracle_fixtures/README.md` as well.

- [ ] **Step 4: Fix the YamlChan defects in C, one commit each with a test line and a news fragment.**
  If strings that look like numbers lose their text (the spec's expected finding, shown by `programs/teststcschan/stcschan-test1-doc3-props.ast`), the fix is the spec's: NATIVE reading hands the Channel each scalar's source text, quoted or not (`GetNextData` :4841 and whatever in the tree-building layer must keep that text), and the ASDF reader is unchanged.
  Add to `testyamlchan.c` a test that a numeric item written quoted (`'2'`) still reads as 2 and that a string item `'1.0'` reads as `1.0`.
  A crash is fixed. Any other class of defect, and any XmlChan defect, is described in the report with a proposed fix and left in the expected-failure table for the controller to rule on; do not fix XmlChan without that ruling.

- [ ] **Step 5: Re-run both builds; `ctest -R "yaml|chanroundtrip|xmlchan"` passes; the expected-failure table holds only what Step 4 left.**

- [ ] **Step 6: Move the pin and run the pin-move checks** (`check_mirror`, `check_c_headers_fresh.sh`, `check_corpus_fresh.sh`, `check_probes_fresh.sh`, both YamlChan oracle `--check`s), re-anchoring `yamlchan.c` citations if `yamlchan.c` changed.
  If the reading layer changed, port the same change into `crates/starlink-ast/src/channel/yamlchan/tree.rs` only as far as keeping the source text beside the typed value (no behavior change for ASDF; the reading corpus must pass unchanged).

- [ ] **Step 7: Record** each fix as a RESOLVED quirk entry and in the maintainer summary, and each remaining expected failure as an open entry. Commit the superproject.

### Task 2: The C capture of NATIVE documents

**Files:**
- Create: `tools/oracle_fixtures/yaml_native_probe.c`, `tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh`
- Create: `crates/starlink-ast/tests/yamlchan_native_oracle/` (`cases.txt`, `inputs/<case>.native`, `<case>.yaml`, `<case>.readback.native`, `docs/<name>.yaml`, `docs/<name>.readback.native` or `docs/<name>.error`)
- Modify: `tools/oracle_fixtures/README.md`, the crate's packaging exclude list as the write oracle is excluded

**Interfaces:**
- Produces: `cases.txt`, one row per case: `<name> <kind> <full> <comment>` with `kind` one of `write` (an input Object C wrote) or `doc` (a hand-written document C read), `full` one of `-1`, `0`, `1`.
  For a `write` case: `inputs/<name>.native` is the Object, `<name>.yaml` what C wrote, `<name>.readback.native` the dump of what C read back from it.
  For a `doc` case: `docs/<name>.yaml` is the document and `docs/<name>.readback.native` C's dump, or `docs/<name>.error` holding C's error name and message, or an empty `docs/<name>.none` when C reads no Object without error.

- [ ] **Step 1: Write the probe and script**, on the pattern of `yaml_write_probe.c` and `recapture_yamlchan_write_oracle.sh`, with a `--check` mode that recaptures to a scratch directory and diffs.

- [ ] **Step 2: Choose the `write` cases**, thirty to forty, each named for the branch it reaches and justified in its `cases.txt` comment: an Object with an item of each scalar type; strings needing each quoting rule (empty, leading and trailing space, a quote, a colon, a `#`, a newline if a class can hold one, non-ASCII, text that looks like a number, a boolean and a null); a 64-bit integer above 2^53; doubles `AST__BAD`, `DBL_MAX`, `DBL_MIN`, a subnormal, negative zero and one needing 17 digits; an Object whose dump repeats an item name across class sections; a FrameSet with variants; a CmpMap and a CmpFrame tree; a Region; a KeyMap holding every entry type and a Table; a Channel, a FitsChan with cards and a YamlChan; an Object with `ID` and `Ident`; and one FrameSet at each of `Full` -1, 0 and 1.
  Inputs come from existing Native fixtures where one fits; a new input is written by the probe from C constructors.

- [ ] **Step 3: Write the `doc` cases**: a scalar, a sequence and an untagged mapping before the Object; two Objects in one document; a flow-style Object; item keys in upper and mixed case; a quoted number for a numeric item; a plain number for a string item; an Object item given a scalar and a scalar item given a mapping; an Object missing a required item; an unknown class under the AST tag; an ASDF document; an empty document.

- [ ] **Step 4: Capture, run `--check`, and commit.**
  Run: `tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh && tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh --check`
  Expected: `--check` reports no difference.
  A C crash or a document C writes and cannot read back is a C defect: fix it as in Task 1 Step 4 and recapture.

### Task 3: The NATIVE writer

**Files:**
- Create: `crates/starlink-ast/src/channel/yamlchan/native/mod.rs`, `crates/starlink-ast/src/channel/yamlchan/native/write.rs`
- Modify: `crates/starlink-ast/src/channel/yamlchan/mod.rs` (`write_object`, the `write` docs, the module docs), `crates/starlink-ast/src/channel/yamlchan/emit.rs` (only to expose what the writer needs), `crates/starlink-ast/src/serial/native_write.rs` (only to share the `IsA` and `use_item` rule)
- Create: `crates/starlink-ast/tests/test_yamlchan_native.rs`, added to the area program that holds `test_yamlchan_write.rs`

**Interfaces:**
- Consumes: `Node`, `NodeItem`, `NodeValue`, `use_item(item, full)`, `full_capped` (`serial/`); `emit::fmt_double`; the oracle of Task 2.
- Produces: `pub(crate) fn write_native_document(base: &mut ChannelBase, node: &Node) -> AstResult<usize>` in `native/write.rs` (the type of `base` is whatever `asdf::write_mapping_document` takes), returning 1.
  `YamlChan::write_object` calls it when `yaml_encoding()` is `Native`, with the Node of `obj`, for every Object class.

- [ ] **Step 1: Write the failing test** `every_object_writes_as_c_writes` in `test_yamlchan_native.rs`: for each `write` row of `cases.txt`, read `inputs/<name>.native`, write it through a `YamlChan` with `YamlEncoding` NATIVE and the row's `Full`, and assert the text equals `<name>.yaml` exactly; assert the number of rows compared equals a constant.
  Add `written_objects_are_unchanged` (the dump of each input before and after the write is the same).

- [ ] **Step 2: Run it.** `cargo test -p starlink-ast --test <area> test_yamlchan_native::` Expected: FAIL with the `AST__NOYAML` "not yet supported" error.

- [ ] **Step 3: Implement the writer.**
  Document start as `StartYamlDoc` (:14125) gives for NATIVE (tag directive `!` to the AST prefix, no ASDF header), an anonymous mapping, the Object under its class name, each nested Object under its item name, as the table in the spec's "Writing" section.
  Share, do not restate, the Native renderer's rule for which items are used and when an `IsA` is written; if that rule lives inside `render_native`'s loop, lift it into a function both call, with the Native tests unchanged.
  An unset scalar that is used writes nothing but counts for `IsA`; an unset Object item is treated as the Native renderer treats it, with a `//` comment giving the reason from the spec.
  Strings are single-quoted, `IsA` and numbers plain, doubles by `fmt_double`, the emitter settings (width, indent from the Indent attribute, line breaks) those C's NATIVE path uses, read from `Write` (:2331) and `StartYamlDoc`.

- [ ] **Step 4: Run the tests until both pass; run the gates.**

- [ ] **Step 5: Commit**, removing `write_not_ported`'s NATIVE use and correcting the `write` docs.

### Task 4: The NATIVE reader

**Files:**
- Create: `crates/starlink-ast/src/channel/yamlchan/native/read.rs`
- Modify: `crates/starlink-ast/src/channel/yamlchan/mod.rs` (`read_object`, `native_not_ported` removed, the `read` docs), `crates/starlink-ast/src/channel/yamlchan/asdf/mod.rs` (`yaml_to_ast`, where the encoding selects the reader, :21076), `crates/starlink-ast/src/channel/yamlchan/tree.rs` (only if Task 1 did not already keep the source text and the fix needs it)
- Modify: `crates/starlink-ast/tests/test_yamlchan_native.rs`

**Interfaces:**
- Consumes: the value tree of `tree::read_values` and its class and tag accessors; the Native reader's Node-to-Object entry point (the function `serial/` uses to build an `AnyObject` from a `Node`, with its nesting limit).
- Produces: `pub(crate) fn read_native(values: &<tree type>, ...) -> AstResult<Option<AnyObject>>` in `native/read.rs`, returning `None` where C's `ReadNative` (:9288) returns NULL without error.

- [ ] **Step 1: Write the failing tests.**
  `every_written_document_reads_back_as_c_reads_it`: each `<name>.yaml` reads to an Object whose dump equals `<name>.readback.native` exactly.
  `every_document_reads_as_c_reads_it`: each `doc` row gives C's dump, C's error (code, and message compared exactly), or no Object.
  `strings_that_look_typed_keep_their_text`: a KeyMap with string entries `1.0`, `0x10`, `true`, `~`, ` 2 ` and the empty string round-trips with the same texts.
  `encoding_selects_what_is_read`: a NATIVE document read with `YamlEncoding` unset reads and leaves `YamlEncoding` NATIVE; an ASDF document read with `YamlEncoding=NATIVE` gives what the Task 2 `doc` case records.
  Each data-driven test asserts its count.

- [ ] **Step 2: Run them.** Expected: FAIL with "Reading is not yet supported by this port."

- [ ] **Step 3: Implement the reader** as the spec's "Reading" section: accept a mapping whose class begins with the AST tag prefix (`GetNativeClass` :4761); items in the tree's order; bookkeeping keys skipped; the `%…%` suffix removed and names lower-cased; a scalar's item text as C's `GetNextData` gives it at the pin Task 1 left (source text if Task 1 made that fix, otherwise the KeyMap's string conversion, which must then be C's); a nested mapping entered without testing its tag, as C does; an error given the context line "Error occurred when reading a native AST object."
  Build the `Node` and hand it to the same entry point the Native reader uses, so unknown classes, missing items and unread items are reported by the shared code.
  Where a C error depends on the order in which C discovers things, follow C's order.

- [ ] **Step 4: Run the tests until all pass; run the gates.**

- [ ] **Step 5: Commit**, removing `native_not_ported` and correcting the `read` docs.

### Task 5: Round trip, the C test, limits

**Files:**
- Modify: `crates/starlink-ast/tests/test_yamlchan_native.rs`, `crates/starlink-ast/tests/test_yamlchan.rs`, `crates/starlink-ast/tests/test_nesting_limits.rs`, `crates/starlink-ast/tests/test_corruptinput.rs`, `crates/starlink-ast/tests/test_xmlchan_corpus.rs` (only if it has no all-fixture NATIVE round trip)

**Interfaces:**
- Consumes: Tasks 3 and 4 through the public API only; Task 1's list of C failures.

- [ ] **Step 1: Write `every_native_fixture_round_trips`.**
  Walk `tests/fixtures/` for every `.map`, `.simp` and `.ast` file; read each Object with the Native reader; write it with a NATIVE YamlChan to a string; read it back; dump both to Native text; assert equality exactly.
  A file the Native reader refuses is counted as unread; assert the counts of files, of files read and of Objects compared against constants.
  `NATIVE_ROUND_TRIP_EXCLUDED` holds `(fixture, reason)` pairs, each reason citing the C expected-failure entry of Task 1; `excluded_round_trips_still_differ` fails when one compares.
  The test carries the cut-down ignore, since the archive holds a subset of the fixtures.

- [ ] **Step 2: Run it; every failure is a port defect unless Task 1 lists it.**
  Fix defects in the writer or reader (or, if the Native dump or load of a class is at fault, in that class, with its own test); do not add an exclusion C does not have.

- [ ] **Step 3: If the port has no all-fixture round trip for XmlChan's NATIVE format, add `every_native_fixture_round_trips_through_xml`** beside the existing XmlChan tests, in the same form, with its own exclusion list bound to Task 1's XmlChan findings.

- [ ] **Step 4: Port `test_native_encoding_roundtrip`** (`testyamlchan.c` :500) into `test_yamlchan.rs` as `native_encoding_roundtrip`: read `lsst_wcs.txt`, write it NATIVE, clear `YamlEncoding`, read back, assert the Objects are equal and `YamlEncoding` is NATIVE; remove whatever placeholder or exclusion stands for it.

- [ ] **Step 5: Limits.**
  In `test_nesting_limits.rs`: an Object nested to the Native reader's limit writes as NATIVE YAML and reads back; a document one level deeper fails with the reader's limit error (run on the 512 KiB thread the file's other at-limit tests use).
  In `test_corruptinput.rs`: truncated and corrupted NATIVE documents return errors and do not panic, on the pattern of the YamlChan cases already there.

- [ ] **Step 6: Run the gates, the wasm32 build (`conda-rust-env-wasm-builds` recipe in the project memory) and the package-archive tests. Commit.**

### Task 6: Records and documentation

**Files:**
- Modify: `crates/starlink-ast/src/guide/channels.rs` (or wherever `guide::channels` lives), `crates/starlink-ast/src/channel/yamlchan/mod.rs` module docs, `CHANGELOG.md`, `PLAN.md`, `CLAUDE.md`, `docs/issues/c-library-quirks.md`, `docs/superpowers/specs/2026-12-11-yamlchan-design.md`, `docs/superpowers/specs/2026-12-16-yamlchan-native-design.md`, `docs/audits/c-docs/ledger.tsv`

- [ ] **Step 1: Guide.** Add the NATIVE half and the writing half, if absent, to the YamlChan section of `guide::channels`, with a doctest that writes a FrameSet as NATIVE and reads it back.
- [ ] **Step 2: `CHANGELOG.md`** under `Unreleased`: YamlChan reads and writes the NATIVE encoding.
- [ ] **Step 3: `PLAN.md`**: mark `testyamlchan.c` fully ported with the new count; remove the temporary-divergence rows for NATIVE; add §6 rows for each exclusion list and limit with their counts (zero where empty); add the new oracle and the C test to the lists of oracles and pin-move checks.
- [ ] **Step 4: Specs.** In the first design, mark the "temporary divergence" notes for NATIVE as removed by this project; in this project's design, add a revision note recording what Task 1 found and what was fixed in C.
- [ ] **Step 5: `CLAUDE.md`**: the Serialisation bullet says YamlChan's NATIVE encoding also walks the `Node` tree.
- [ ] **Step 6: `test_c_docs_audit` rows** for any public item whose documentation changed; run the docs gate and the whole test suite. Commit.

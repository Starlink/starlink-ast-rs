# YamlChan, project 2: writing ASDF — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `YamlChan::write` writes a FrameSet, Frame or Mapping as ASDF, byte for byte what the C library built with libyaml writes.

**Architecture:** One Rust function per C writer builds C's tree of `KeyMap`s (`SortBy=AgeDown`, with C's `YAMLTAG`, `YAMLSEQ`, `<key>_QUOTE` and `<key>_TAG` entries); `SimplifyAsdf` rewrites that tree for each step; an emission layer walks it into `libyaml-safer` emitter events and splits the output into sink lines as C does.
A capture of what C writes for a set of Objects that reaches every writer is the gate.

**Tech Stack:** Rust 2024, `libyaml-safer` 0.3 (new dependency, emitter only), the ported `KeyMap`, the existing `Channel` sink machinery; a C probe under `tools/oracle_fixtures/` linked against the reference library.

**Spec:** [`docs/superpowers/specs/2026-12-13-yamlchan-write-design.md`](../specs/2026-12-13-yamlchan-write-design.md), under [`2026-12-11-yamlchan-design.md`](../specs/2026-12-11-yamlchan-design.md).
Read both, then `CLAUDE.md` ("Before porting a class", "Stop signals", "Comparators and skip modes") and `docs/porting-hazards.md` H1, H2 and H4.

## Global Constraints

- Branch `u/timj/yamlchan-write` in the superproject, stacked on `u/timj/yamlchan-read`; `u/timj/yaml-corpus` in the submodule, to which commits are only added. Never push either.
- The port does what `yamlchan.c` does at pin `a58d9e63`, which fixes the five crashes of the writer that Task 1 found, gives the sink whole lines, writes numbers as YAML 1.1 spells them, writes an inverted ZoomMap with the factor it applies, writes a PermMap with constant outputs as astropy writes the same model, writes the `mapping` of a `remap_axes` with one output as a sequence, and writes a `divide` only when its operands and inverse can be written, with its operands in the directions it uses them and never for an inverted Mapping, writes no MatrixMap in a direction for which it has no matrix, writes every axis of a Frame of more than ten, stops a write at an error from matching a CmpMap as one transform, and fixes the defects of the defect round: the direction of a merged conversion between radians and degrees, the custom inverse of a merged `scale` or `affine`, the name and inverse of a `compose` simplified to one transform, the direction of each Mapping of a FrameSet's path, the permutations of a `divide`, a SkyFrame or PolyMap ASDF cannot describe, a MatrixMap whose bad value stands for a lost inverse, the matching of an `affine` or `rotate3d` in parallel, and a CmpMap written after an inverted write, and the defects of the second defect round: the CmpMaps marked after a failed match, a conversion or identity with a custom inverse, the default Symbol and Label of each axis, a vector of one value and the steps of a FrameSet of one Frame, the number of axes of a frame that lists none of its properties, and the axes of a WcsMap whose longitude is not its first, and the fixes of the final review: the search of a CmpMap that has an Ident, a Mapping held twice by a CmpMap in each of its directions, and an Invert attribute left unset. The line numbers below are those of the file when this plan was written; the Rust sources cite the pin.
- Every writer is a port of the C function of the same name; none is written from the ASDF schemas.
- The bytes are C's: key order, tag versions, quoting, number text, line folds.
- The KeyMap tree is built in C's shape (the same keys in the same order, the same nesting of compose and concatenate), not an equivalent one.
- No tolerance, threshold or iteration count that `yamlchan.c` does not have (C's own, such as the `1e-12` and `1e-8` of `WriteZoomMap`, are ported with a comment citing the line).
- `write` changes nothing in the Object it is given.
- An Object ASDF cannot hold gives `Ok(0)`, nothing in the sink, no error.
- No skip mode in any oracle test; a case that cannot match goes in a named list with a reason and a companion test that fails when it starts matching; every such list is counted in `PLAN.md` §6.
- No panic for any Object; no `unsafe`; no C in `starlink-ast`.
- `libyaml-safer` is named in `channel/yamlchan/emit.rs` and nowhere else.
- Error codes and message text are C's, verbatim, wherever `yamlchan.c` issues the message.
- Public API uses typed accessors and `#![warn(missing_docs)]`; rendered docs cite no C file, line or internal C name (keep those in `//` comments).
- Every new `.rs`, `.c`, `.py` and `.sh` file opens with the two header lines `test_source_headers` requires.
- Each commit is `cargo fmt`, `cargo clippy --workspace -- -D warnings` and `cargo test -p starlink-ast --test serial` clean.
- Oracle files live in `crates/starlink-ast/tests/yamlchan_write_oracle/`, are read at run time from `CARGO_MANIFEST_DIR`, and are not in the crate archive: tests that read them carry `#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]` unless the directory is added to the archive's `include` list as `tests/yamlchan_read_oracle/` is (follow whichever that directory does).
- A crash or sanitizer error inside the C library is reported as BLOCKED with its reproducer; the controller arranges the C fix.

## Review Focus

- A Mapping nested deeper than the stack allows: an error, not an overflow.
- A document longer than libyaml's 16 KB output buffer: C's lines, byte for byte, and it reads back to the same Object.
- A number that is `AST__BAD`, NaN, infinite, negative zero or needs an exponent: C's text.
- A string value that libyaml must quote or fold (empty, with a colon, longer than the width, not ASCII): C's text.
- An Object written twice, and an Object written after a failed write: the same bytes, and the Object unchanged.

## File structure

| File | Holds | C |
|---|---|---|
| `tools/oracle_fixtures/yaml_write_probe.c` (extended) | writes each oracle case with the reference library | — |
| `tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh` | builds the probe, rewrites the oracle, `--check` compares | — |
| `crates/starlink-ast/tests/yamlchan_write_oracle/` | `cases.txt`, each case's input and C's output, `README.md` | — |
| `src/channel/yamlchan/emit.rs` | document start and end, events, `fmt_double`, sink line splitting, the tree walk | `StartYamlDoc` :13266, `EndYamlDoc` :2433s, `StartYamlMapping` :13354, `StartYamlSequence` :13433, `StoreYaml0C/0D/0I/1C/1D/1I` :13585-14437, `FmtDouble` :3335, `AstYamlWriter` :6617, `WriteValues` :17883, `WriteYamlObject` :18431, `WriteYamlEntry` :18570 |
| `src/channel/yamlchan/asdf/write/mod.rs` | module doc (owned values where C mutates), `write_object` entry | `Write` :2167-2199 |
| `…/write/tree.rs` | `start_asdf_keymap`, `start_asdf_transform`, `store_*`, `store_keymap`, `get_name`, tag table | :13114, :13190, :13502-13993, :14440, :5107 |
| `…/write/leaf.rs` | the `WriteAsdf*` leaf writers, `wcsmap_asdf_class` | :14572-16216 (but Frame, BaseFrame, CelestialFrame, Step), :16329, :17950, :19537-19825 |
| `…/write/mappings.rs` | `write_mapping`, per-class writers, `write_proxy*`, `add_r2d` | :16763, :16539, :16879-17398, :17407-17614, :17616-17881, :18116-18429, :19827-20027, :2223 |
| `…/write/patterns.rs` | `is_asdf_transform`, `find_affine`, `find_rotate3d`, `find_divide`, `compact_map_list` | :5954, :2672, :2909, :3100, :2855, :2627, :12553 |
| `…/write/frames.rs` | `write_frame`, `write_asdf_frame`, `write_asdf_celestial_frame`, `write_asdf_base_frame`, `write_asdf_step`, `write_asdf_wcs`, `write_frameset` | :16651, :15268, :14798, :14664, :16218, :16410, :16706 |
| `…/write/simplify.rs` | `simplify_asdf`, `expand_asdf`, `merge_asdf` | :12686, :2477, :6711 |
| `tests/test_yamlchan_write.rs` | the oracle test, read-back, the ported `testyamlchan.c` writing tests | — |

A writer returns `AstResult<Option<KeyMap>>`: `None` is C's NULL, "this cannot be written", and it propagates as C's does through `store_keymap`.

## Shared test conventions

- `cases.txt` has one row per case: a name, then `key=value` fields.
  `input=native:<file>` (a Native dump read with a `Channel`) or `input=built` (the probe and the Rust test each build it, under the case's name); `root=frameset|frame|mapping`; optional `indent=<n>`, `preservename=1`; `expect=asdf|nothing|error`.
- For `expect=asdf` the oracle holds `<name>.asdf` (C's bytes) and `<name>.readback.native` (what C reads back from them, or `<name>.readback.error`).
  For `expect=error`, `<name>.error` holds C's status name and message.
- The Rust test compares bytes exactly on macOS aarch64 and, elsewhere, token by token with numbers within libm rounding, using the comparison `test_stcschan_corpus.rs` uses for written text (`corpus_text_eq`), moved to a shared test helper if it is not one already.
- `WRITE_ORACLE_EXCLUDED: &[(&str, &str)]` (name, reason) is the only exclusion list; `excluded_cases_still_differ` fails when a listed case matches.

---

### Task 1: The capture of what C writes

**Files:**
- Modify: `tools/oracle_fixtures/yaml_write_probe.c`, `tools/oracle_fixtures/README.md`
- Create: `tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh`, `crates/starlink-ast/tests/yamlchan_write_oracle/{cases.txt,README.md,…}`
- Possibly: `reference/starlink-ast/src/yamlchan.c` and `ast_tester/testyamlchan.c` (C crash fixes only, as separate submodule commits), `docs/issues/c-library-quirks.md`

**Interfaces:**
- Produces: the oracle directory and `cases.txt` in the form of "Shared test conventions"; `recapture_yamlchan_write_oracle.sh [--check]`; a findings section in the task report answering the questions below.

- [ ] **Step 1:** Extend the probe to take a case name and an output directory, read `cases.txt`, and for each case obtain the Object (read the Native file, or build it by name), write it through a YamlChan with the case's settings and a sink that records each line, record the return value and any error, and for a written document read it back and dump the result.
- [ ] **Step 2:** Write the cases.
  (a) every object row of `tests/fixtures/yaml/corpus.txt`, by its `.native`, as a FrameSet;
  (b) the hand-built Objects of `testyamlchan.c`'s writing tests (the table in `.superpowers/sdd/2026-12-13-yamlchan-write/c-writer-survey.md` §6);
  (c) `tanSipWcs.txt` and `lsst_wcs.txt`;
  (d) cases aimed at each writer branch, found by walking each function of "File structure": every projection `WcsMapAsdfClass` names, with parameters set, 2 axes and more; UnitMap; ZoomMap of 1 and 3 axes, inverted, and with the degree and radian factors; ShiftMap of 1 and 3; WinMap of 1, 2, 3 and 4; MatrixMap 2x2 full, diagonal and 3x3; PermMap as a permutation, with one constant, with several, inverted; PolyMap of 1 and 2 outputs with and without an inverse, a constant polynomial, 3 inputs; ChebyMap 1-D and 2-D; SphMap both ways; TranMap; CmpMap series and parallel, nested, with each pattern (affine, rotate3d, divide) and near misses of each; each SkyFrame system with and without epoch, equinox and observer; a Frame of 1, 2 and 3 axes with and without symbols, units and labels; FrameSets of 1, 2 and 4 Frames, with the current Frame not last and the base not first; each as a bare Mapping or Frame as well as in a FrameSet where that changes the path;
  (e) values: `AST__BAD`, NaN, infinity, `-0.0`, `1e20`, `1e-20`, `0.1`, an integer-valued double, in a shift or scale;
  (f) strings: a Domain, Label, Symbol, Unit, ID and Ident that are empty, hold a colon, a `#`, a quote, leading and trailing spaces, non-ASCII text, and more than 80 characters;
  (g) settings: Indent 1, 2, 4, 9, 10; PreserveName on and off with ID and Ident set and unset;
  (h) Objects C does not write: SpecFrame, TimeFrame, CmpFrame, a Region, MathMap, LutMap, a ZPN WcsMap, each alone and as a step between SkyFrames and between plain Frames;
  (i) size: a document just under and well over 16384 bytes (a PolyMap with many coefficients, and a long chain).
- [ ] **Step 3:** Run it under the reference build and again under an AddressSanitizer build of the library.
  A crash or sanitizer report that is the library's is a C defect: confirm it is not the probe, then stop and report BLOCKED with the reproducer for that case, continuing with the others.
- [ ] **Step 4:** Write `recapture_yamlchan_write_oracle.sh` after `recapture_yamlchan_read_oracle.sh`, with `--check`.
- [ ] **Step 5:** In the report, answer from the captures, citing the case:
  1. Does C break a line at each flush of libyaml's output buffer in a document over 16 KB, and is the result valid YAML that C reads back?
  2. Is `.0` appended to exponent forms, `<bad>`, `nan` and `inf`?
  3. In what order are the parameters of each projection written?
  4. Is an inverted ZoomMap written with the uninverted factor?
  5. After a write, does a Native dump of the Object differ from one made before (Proxy `NOTASDF`, Invert), and does a second write of the same Object give the same bytes?
  6. What do Indent 1 and 10 give?
  7. Which cases of (h) give 0 with no error, which an error, which crash?
  8. Does every written document read back in C, and which do not?
- [ ] **Step 6:** Add a quirk entry to `docs/issues/c-library-quirks.md` for each defect the captures confirm, in the file's form. Commit.

### Task 2: The emission layer

**Files:**
- Create: `crates/starlink-ast/src/channel/yamlchan/emit.rs`
- Modify: `crates/starlink-ast/Cargo.toml`, workspace `Cargo.toml` (`libyaml-safer`), `channel/yamlchan/mod.rs`
- Test: unit tests in `emit.rs`; `tests/test_yamlchan_write.rs` (created here with its first tests)

**Interfaces:**
- Consumes: Task 1's oracle and its answers 1, 2 and 6.
- Produces:
  - `pub(crate) fn fmt_double(value: f64) -> String` (`FmtDouble` with `AST__DBL_DIG` 17).
  - `pub(crate) fn write_values(base: &mut ChannelBase, indent: i32, key: &str, tree: &KeyMap) -> AstResult<()>`: the whole ASDF document for a root key and its tree, header line to the `...` line, into the channel's sink.
  - The tree conventions as `pub(crate) const YAMLTAG`, `YAMLSEQ`, `QUOTE_SUFFIX`, `TAG_SUFFIX`, with C's spellings.

- [ ] **Step 1:** Tests first: `fmt_double` on the values of Task 1 (e) with C's text from the captures; a hand-built tree for one small oracle case (`scale` as a bare Mapping) giving the oracle's bytes.
- [ ] **Step 2:** Port the layer. `libyaml-safer`'s emitter writes into a buffer the port owns; the port hands that buffer to the sink a whole line at a time, as C does, and any text left without a newline at the end of the document as a last line.
- [ ] **Step 3:** If `libyaml-safer` gives different bytes from C for any capture, find the line in its emitter that differs from libyaml's; report it before porting the emitter in-tree.
- [ ] **Step 4:** Commit.

### Task 3: The tree builders and leaf writers

**Files:**
- Create: `asdf/write/{mod.rs,tree.rs,leaf.rs}`
- Test: unit tests beside each; oracle cases through `emit::write_values`

**Interfaces:**
- Consumes: `emit` from Task 2.
- Produces: `start_asdf_keymap(tag: &str, is_seq: bool) -> KeyMap`; `start_asdf_transform(w: &mut Writer, tag: &str, name: Option<&str>, inverse: Inverse) -> AstResult<Option<KeyMap>>`; `store_0c/1c/0d/0i/1d/1i`; `store_keymap(parent: Option<KeyMap>, key: &str, child: Option<KeyMap>) -> Option<KeyMap>` (C's NULL propagation); `get_name`; one `write_asdf_<name>` per leaf writer with C's arguments; `wcsmap_asdf_class(type) -> Option<(&'static str, &'static [&'static str])>` giving the tag and the parameter keys in the order C writes them (Task 1 answer 3).
  `Writer` is the per-write state: the channel's PreserveName, and whatever replaces C's `NOINV` and `NOTASDF`.
  `Inverse` is C's `mapinv` argument: none, a Mapping to write, or a KeyMap already built.

- [ ] **Step 1:** Write the module doc of `asdf/write/mod.rs`: how each C mutation (temporary Invert, Proxy `NOINV`, Proxy `NOTASDF`) maps onto owned values.
- [ ] **Step 2:** Tests first, one per leaf writer, comparing its tree written through `write_values` with the bytes of an oracle case that is that transform alone, or with the fragment of a larger case.
- [ ] **Step 3:** Port `tree.rs`, then each leaf writer. `write_asdf_compose`, `write_asdf_concatenate` and `write_asdf_divide` take a callback or a later-filled dispatch for `WriteMapping`; wire them to a stub that Task 4 replaces.
- [ ] **Step 4:** Commit.

### Task 4: The Mapping writers

**Files:**
- Create: `asdf/write/mappings.rs`
- Modify: `asdf/write/mod.rs`
- Test: `tests/test_yamlchan_write.rs`

**Interfaces:**
- Consumes: Task 3.
- Produces: `write_mapping(w: &mut Writer, map: &dyn Mapping, inverted: bool, mapinv: Inverse, name: Option<&str>) -> AstResult<Option<KeyMap>>` and the per-class writers; `write_proxy` for the `divide` and `fitswcs_imaging` proxies the reader leaves in the associated KeyMap; `add_r2d`; `write_cmpmap` decomposing into compose or concatenate, calling `patterns::is_asdf_transform`, which until Task 5 reports no match.
  `YamlChan::write` for a Mapping that is not a Frame, through `write_values` with the key `transform`.

- [ ] **Step 1:** The oracle test in `tests/test_yamlchan_write.rs`: every `root=mapping` case, with the cases that need Task 5 or 6 in a `PENDING` list that this plan's last task must leave empty (a pending case is one whose writer does not exist yet; it is not an exclusion).
- [ ] **Step 2:** Port each writer, in the order of `WriteMapping`'s dispatch.
- [ ] **Step 3:** The nesting limit: find what depth of CmpMap the writer's recursion survives on a 1 MiB stack in a debug build, compare with the port's existing limits, and refuse above the limit chosen with an error; test at the limit and one past it.
- [ ] **Step 4:** Commit.

### Task 5: The CmpMap patterns

**Files:**
- Create: `asdf/write/patterns.rs`
- Modify: `asdf/write/mappings.rs`

**Interfaces:**
- Consumes: Task 4; the port's `simplify::map_list`; the port's equivalent of `astMtrEuler` (port it beside MatrixMap if absent); the reference MathMap of `GetRefMap` (:1346-1549).
- Produces: `is_asdf_transform(w: &mut Writer, map: &CmpMap, inverted: bool) -> AstResult<Matched>` where `Matched` is none, a single proxy to write, or the left-nested replacement chain.

- [ ] **Step 1:** Move the affine, rotate3d and divide cases and their near misses out of `PENDING`; they fail.
- [ ] **Step 2:** Port `find_affine`, `find_rotate3d`, `find_divide`, `compact_map_list` and the rebuild, keeping C's behavior where the survey's §7 lists a defect that Task 1 confirmed.
- [ ] **Step 3:** Commit.

### Task 6: Frames, steps and simplification

**Files:**
- Create: `asdf/write/{frames.rs,simplify.rs}`
- Modify: `asdf/write/mod.rs`, `channel/yamlchan/mod.rs`

**Interfaces:**
- Consumes: Tasks 4 and 5; the reader's `GetUCD` port; the port's equivalent of `astFrameChain` (port it beside FrameSet if absent).
- Produces: `write_frame`, `write_frameset`, `simplify_asdf(tree: KeyMap) -> AstResult<(KeyMap, bool)>`; `YamlChan::write` complete for the ASDF encoding (the NATIVE encoding still returns its error); the read sets YamlEncoding when unset, as C's does, if it does not already.

- [ ] **Step 1:** Move every remaining case out of `PENDING`.
- [ ] **Step 2:** Port the frame writers, then `expand_asdf`, `merge_asdf`, `simplify_asdf`, then `write_asdf_step`, `write_asdf_wcs`, `write_frameset`.
- [ ] **Step 3:** The five C crashes fixed at pin `05c6b26e` (`docs/issues/c-library-quirks.md`): the port does what the fixed C does.
- [ ] **Step 4:** Replace `write_is_an_error` with tests that the NATIVE encoding alone is refused. Commit.

### Task 7: Read-back, the C tests and the records

**Files:**
- Modify: `tests/test_yamlchan_write.rs`, `tests/test_yamlchan.rs`, `PLAN.md`, `CHANGELOG.md`, `docs/issues/c-library-quirks.md`, `src/guide/` (the YamlChan section), the design specs (a dated revision for anything the build corrected)

- [ ] **Step 1:** Read-back: every `expect=asdf` case's `.asdf` read by the port gives `<name>.readback.native`, or fails as `<name>.readback.error` says.
- [ ] **Step 2:** `written_objects_are_unchanged`: each case's Object dumps the same before and after its write, and a second write gives the same bytes.
- [ ] **Step 3:** Port the writing tests of `testyamlchan.c` that `PLAN.md`'s tracker lists as waiting, and mark them.
- [ ] **Step 4:** `PENDING` is deleted. `PLAN.md` §6 counts `WRITE_ORACLE_EXCLUDED` and any limit added; the temporary-divergence row for writing is narrowed to NATIVE; `CHANGELOG.md` has the entry; the guide's YamlChan section covers writing.
- [ ] **Step 5:** Run every gate of the spec's "Tests and gates" 5 and record each result line. Commit.

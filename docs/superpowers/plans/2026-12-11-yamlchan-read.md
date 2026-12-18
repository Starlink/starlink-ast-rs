# YamlChan, project 1: the class and reading ASDF — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust `YamlChan` that reads every ASDF document the C `YamlChan` reads, to the same FrameSet, with C's errors.

**Architecture:** `saphyr-parser` turns source lines into YAML events; `tree.rs` builds C's tree of `KeyMap`s from them, stopping at the end of the first `gwcs/wcs` mapping; one Rust function per C reader turns the tree into Frames and Mappings.
A corpus captured from the C library, with a C checker that must pass, is the gate.
Writing and the NATIVE encoding are later projects and return an error until then.

**Tech Stack:** Rust 2024, `saphyr-parser` 0.4 (new dependency), the ported `KeyMap`, the existing `Channel`, `Source` and `Serializable` machinery; C and CMake in the `reference/starlink-ast` submodule for the corpus checker.

**Spec:** [`docs/superpowers/specs/2026-12-11-yamlchan-design.md`](../specs/2026-12-11-yamlchan-design.md).
Read it first, then `CLAUDE.md` ("Before porting a class", "Stop signals", "Comparators and skip modes") and `docs/porting-hazards.md` H1, H2 and H4.

## Global Constraints

- Branch `u/timj/yamlchan-read` in the superproject; `u/timj/yaml-corpus` in the submodule. Never push either.
- The port does what `yamlchan.c` does at pin `a58d9e63` (the corpus branch `u/timj/yaml-corpus` on `f0b825e2`, with its fixes of a null transform on a step that is not the last, of the crashes of the compound and other readers on invalid documents, of a sky projection of an unsupported version, of `keymap.c`'s failed append of an element, of the order of the rows of an array of more than ten rows, of a `divide` of transforms with no outputs, of five crashes of the writer, of the line breaks of its sink, of the text of its numbers, of an inverted ZoomMap, of hexadecimal numbers with a fraction, of quoted spellings of NaN and infinity, of copying a YamlChan, of PermMaps with constant outputs, of the writing of a divide, of the writing of a MatrixMap with no matrix in the direction written, of the writing of a Frame of more than ten axes, of the error path of the writing of a CmpMap, and of the reading of a frame of more than ten axes, of a celestial frame whose latitude comes first, of the HEALPix projections and of `barycentricmeanecliptic`, of the number of axes of a frame given by `naxes` or by its being a `frame2d`, of the folding of a PermMap with its custom inverse, and of the matching of a whole class name; the commits after it change the writer and comments only), no more. No change to `reference/starlink-ast/src/`.
- Every reader is a port of the C reader of the same name, read from `reference/starlink-ast/src/yamlchan.c`; none is written from the ASDF schemas.
- Error codes and message text are C's, verbatim, British spelling included, wherever `yamlchan.c` issues the message.
- Mappings are constructed in C's shape (the same classes, nesting, series or parallel, `Invert` flags), not merely C's arithmetic.
- No tolerance, threshold or iteration count that `yamlchan.c` does not have. The two port-only limits this plan adds (nesting depth, alias expansion) are named constants, documented as port-only, and listed in `PLAN.md` §6.
- No skip mode in any corpus test; a case that cannot match goes in a named list with a reason and a companion test that fails when it starts matching.
- No panic on any input; no `unsafe`; no C in `starlink-ast`.
- `saphyr-parser` is named in `channel/yamlchan/events.rs` and nowhere else.
- Public API uses typed accessors, 1-based axes, `#![warn(missing_docs)]`; rendered docs cite no C file, line or internal C name (keep those in `//` comments).
- Every new `.rs`, `.c` and `.sh` file opens with the two header lines `test_source_headers` requires.
- Each commit is `cargo fmt`, `cargo clippy --workspace -- -D warnings` and `cargo test -p starlink-ast --test serial` clean.
- Fixtures are read at run time from `CARGO_MANIFEST_DIR`, never with `include_str!`; fixture paths go in `DIST_MANIFEST` and the `include` list of `crates/starlink-ast/Cargo.toml`.
- Prose in Markdown is one sentence per line, American English.

## Review Focus

Inputs the spec implies but does not gate, most likely to bite first; each has a test in the task named.

1. A document whose `gwcs/wcs` object is nested below the top level (the Roman layout): `Notmp`, "No suitable object was found in the supplied YAML text", not a panic and not a FrameSet (Task 5).
2. A whole ASDF file with binary bytes after `...`, through `FileSource`: the read succeeds, because nothing after the WCS is asked for (Task 4).
3. An alias bomb (anchors that each alias the previous one several times): the read fails with an `AstError` within the alias-expansion limit, in bounded time and memory (Task 4). C shares the anchored entry by reference count; the port's owned KeyMaps copy it, so this hazard is the port's own.
4. An empty source, a source of only comments, and a document whose top level is a scalar or a sequence: C's outcome for each, captured in the refusal corpus (Tasks 1 and 4).
5. CRLF line endings and a leading UTF-8 byte-order mark: the same FrameSet as the LF, mark-free document (Task 3).

---

## File structure

| File | Responsibility |
|---|---|
| `Cargo.toml`, `crates/starlink-ast/Cargo.toml` | `saphyr-parser` workspace dependency; `"/tests/fixtures/yaml/**"` in `include` |
| `crates/starlink-ast/src/channel/mod.rs` | `ChannelConfig::yamlchan()`, `pub mod yamlchan`, re-exports, the YamlChan paragraphs of the `Channel::read` and `write` docs |
| `crates/starlink-ast/src/lib.rs` | re-export `YamlChan`, `YamlEncoding` beside `XmlChan` |
| `crates/starlink-ast/src/serial/mod.rs`, `object_text.rs`, `native_stream.rs` | `AnyObject::YamlChan(Box<YamlChan>)` and its arms, the class row, the class-chain row |
| `channel/yamlchan/mod.rs` | `YamlChan`, `YamlEncoding`, constructors, attributes, `impl Channel`, `impl Serializable`, the module doc including the state-mapping paragraph |
| `channel/yamlchan/events.rs` | `YamlEvent`, `EventReader`: source lines in, events out |
| `channel/yamlchan/tree.rs` | `ReadState`, `read_values` and the KeyMap tree builders |
| `channel/yamlchan/asdf/mod.rs` | `yaml_to_ast`, `read_transform`, the dispatch |
| `channel/yamlchan/asdf/class.rs` | `get_asdf_class`, `is_a`, the class-test table, the `get0_*` and `get1_*` getters |
| `channel/yamlchan/asdf/values.rs` | `read_ndarray`, `read_sequence`, `get_quantity`, `get_quantity_v`, `get_time`, `read_earth_location` |
| `channel/yamlchan/asdf/frames.rs` | `read_wcs`, `read_step`, `read_frame`, `read_base_frame`, `read_celestial_frame`, `get_ucd` |
| `channel/yamlchan/asdf/simple.rs` | the transforms with no child transform |
| `channel/yamlchan/asdf/compound.rs` | the transforms with children, the polynomials, `fitswcs_imaging` |
| `tests/test_yamlchan.rs`, `tests/test_yamlchan_corpus.rs` | the unit-level tests and the port of `testyamlchan.c`; the corpus |
| `tests/fixtures/yaml/` | the corpus, mirrored from the submodule |
| submodule: `ast_tester/check_yaml_corpus.c`, `ast_tester/fixtures/yaml/**`, `ast_tester/CMakeLists.txt`, `cmake/yaml_corpus_*.cmake`, `fixtures/DIST_MANIFEST`, `newsfragments/+yaml-corpus.build`, `PLAN.md` | the C corpus and its checker |

### C function to Rust item

The lines are those of `yamlchan.c` when this plan was written; the Rust sources cite the pin.

| C | Line | Rust | Task |
|---|---|---|---|
| attributes, `GetIndent`, `SetIndent`, `Dump`, loader | 20188–20314, 1101, 1645, 20327, 21048 | `YamlChan`, `ChannelConfig::yamlchan`, `Serializable` | 2 |
| `AstYamlReader` | 6446 | `events::EventReader` | 3 |
| `ReadValues`, `ReadYAMLMapping`, `ReadYAMLItem`, `ReadYAMLEvent`, `ReadYAMLSequence`, `ReadYAMLAlias`, `StoreAnchor`, `PutIntoKeyMap` | 11461, 12148, 12086, 11907, 12253, 11782, 13619, 6892 | `tree::read_values` and same-named private functions | 4 |
| `Read`, `YamlToAst` | 1434, 20027 | `YamlChan::read`, `asdf::yaml_to_ast` | 5 |
| `GetAsdfClass`, `IsA`, `MAKE_TEST` table, `IsATransform`, `IsASkyProjection` and its families | 4119, 5355, 5670–5803, 5826, 5850–5891 | `asdf::class` | 5 |
| `Get0A`, `Get0C`, `Get0D`, `Get0I`, `Get1A`, `Get1C`, `Get1D`, `Get1I` | 3385–4117 | `asdf::class::get0_a` … `get1_i` | 5 |
| `ReadNDArray`, `ReadSequence`, `GetQuantity`, `GetQuantityV`, `GetTime`, `ReadEarthLocation` | 8793, 10052, 4639, 4746, 5119, 8048 | `asdf::values` | 5 |
| `ReadWcs`, `ReadStep`, `ReadFrame`, `ReadBaseFrame`, `ReadCelestialFrame`, `GetUCD` | 11599, 11020, 8316, 7200, 7333, 5290 | `asdf::frames` | 5 |
| `ReadTransform` | 11165 | `asdf::read_transform` | 5 (dispatch, name), 7 (inverse folding) |
| `ReadIdentity`, `ReadScale`, `ReadMultiplyScale`, `ReadShift`, `ReadRemapAxes`, `ReadConstant`, `ReadLinear1d`, `ReadPlanar2d`, `ReadRotate2d`, `ReadRotate3d`, `ReadRotateSequence3d`, `ReadAffine`, `ReadSphericalCartesian`, `ReadSkyProjection` | 8502, 9985, 8653, 10314, 9451, 7752, 8565, 8974, 9590, 9671, 9861, 7047, 10636, 10381 | `asdf::simple` | 6 |
| `ReadCompose`, `ReadConcatenate`, `ReadDivide`, `ReadFixInputs`, `ReadPoly`, `ReadPolynomial`, `ReadOrthoPolynomial`, `ReadFitswcsImaging`, and `SimplifyAsdf`, `SetNotAsdf`, `GetRefMap` where the read path calls them | 7533, 7639, 7842, 8137, 9054, 9386, 8909, 10737, 12634, 12501, 1230 | `asdf::compound` | 7 |

`ReadNative` (8720) and everything under `Write` are not in this plan.

## Shared test conventions

- Both test files join `tests/serial/main.rs` as `#[path = "../test_yamlchan.rs"] mod test_yamlchan;` pairs in alphabetical order. Run one with `cargo test -p starlink-ast --test serial test_yamlchan::`.
- `test_yamlchan.rs` helpers: `fn read_yaml(text: &str) -> AstResult<Option<AnyObject>>` (`YamlChan::from_string(text)`, one `read()`); `fn dump(obj: &AnyObject) -> String` (as in `test_xmlchan.rs`); `fn fixture(name: &str) -> String` (text of `tests/fixtures/programs/testyamlchan/<name>`).
- Corpus dumps are compared with `assert_corpus_text` from `tests/common/mod.rs`; `.error` files exactly, as `format!("{}\n{}\n", c_name(err.code()), err.message())`.
- Tests that read a `yaml/` fixture outside `DIST_MANIFEST` carry `#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]`.

---

### Task 1: The C corpus and its checker

**Files (submodule, branch `u/timj/yaml-corpus` from the current pin):**
- Create: `ast_tester/check_yaml_corpus.c`, `ast_tester/fixtures/yaml/README.md`, `ast_tester/fixtures/yaml/corpus.txt`, `ast_tester/fixtures/yaml/<name>.asdf`, `ast_tester/fixtures/yaml/<name>.native`, `ast_tester/fixtures/yaml/rejected/<name>.asdf`, `ast_tester/fixtures/yaml/rejected/<name>.error`, `cmake/yaml_corpus_regen.cmake`, `cmake/yaml_corpus_negative.cmake`, `newsfragments/+yaml-corpus.build`
- Modify: `ast_tester/CMakeLists.txt` (after the XML corpus block), `ast_tester/fixtures/DIST_MANIFEST`, `PLAN.md` (the test list)

**Files (superproject):**
- Modify: `reference/starlink-ast` (the pin), `crates/starlink-ast/tests/fixtures/DIST_MANIFEST`, `crates/starlink-ast/Cargo.toml` (`include`)
- Create: `crates/starlink-ast/tests/fixtures/yaml/**`, a byte copy

**Interfaces:**
- Produces: the layout below, read by Tasks 4 to 8; `check_yaml_corpus [--write] <fixtures-dir> <name>`, exit 0 when the C library meets the row's expectation.

**Layout** (model every detail not stated here on `check_xml_corpus.c` and `fixtures/xml/README.md`):

- `corpus.txt`: `<name> kind=object|rejected [preservename=0|1]`, `#` comments. `preservename` defaults to 0.
- An `object` row: `<name>.asdf` read through `astYamlChan(source, NULL, "PreserveName=<n>")`; the default-`astChannel` dump of the result must be `<name>.native`. After the read, `astTest(chan, "YamlEncoding")` must be true and the value `ASDF`.
- A `rejected` row: `rejected/<name>.asdf` must fail; `rejected/<name>.error` holds the status name on line 1 and the first message after the context line on line 2, captured as `check_xml_corpus.c` captures it. For a parser failure (`AST__LYAML`) line 2 is the prefix line only (`astRead(YamlChan): libyaml parse error:`).
- A row whose read returns NULL with `astOK` true is kind `rejected` with `.error` holding the single line `NULL`.
- The checker is built only when `HAVE_YAML` (libyaml) is defined, and the CMake tests are registered under the same condition.
- Dumps compared by `compare_dumps.c` with the settings `check_xml_corpus.c` uses; `.error` files exactly.

**Object rows.** The seven existing fixtures copied from `fixtures/programs/testyamlchan/*.asdf` under their own names, then hand-written documents, each the smallest WCS (one pixel frame, one step, one celestial or 2-D frame) that exercises its subject:

| Group | Rows |
|---|---|
| each transform of `ReadTransform`'s dispatch | one row per class: `identity`, `scale`, `multiplyscale`, `remap-axes`, `shift`, `compose`, `concatenate`, `constant`, `divide`, `fix-inputs`, `affine`, `rotate2d`, `rotate-sequence-3d` (native and cartesian `rotation_type`), `rotate3d`, `linear1d`, `ortho-polynomial` (Chebyshev, 1-D and 2-D), `planar2d`, `polynomial` (one-input, separable, cross terms, constant), `spherical-cartesian` |
| sky projections | one row per `MAKE_TEST` projection class (`yamlchan.c:6039–6065`), named `proj-<class>` |
| frames | one row per celestial frame class (`icrs`, `fk4`, `fk4noeterms`, `fk5`, `galactic`, `supergalactic`, `altaz`, ecliptic), `frame2d`, a frame with `obstime` in each of `iso`, `byear`, `jyear`, `jd`, `mjd`, a frame with an earth location |
| value forms | a matrix and a translation as ndarray and as nested sequence; an ndarray with no `data`; a quantity scalar and vector |
| structure | `alias` (an anchored transform used twice), `inverse-permmap`, `inverse-polymap`, `inverse-tranmap` (an explicit `inverse` of each kind), `name-id` and `name-ident` (the same named transform with `preservename` 0 and 1), `binary-trailer` (a document followed by `...` and non-UTF-8 bytes), `crlf` and `bom` (Review Focus 5), `multi-step` (three steps) |

A row C cannot read is not dropped: it moves to `rejected` with C's error, and a line in the superproject's `docs/issues/c-library-quirks.md` if the failure looks like a C defect.

**Rejected rows:** `unsupported-transform`, `bad-major`, `bad-minor`, `no-version`, `bad-version-format`, `missing-property`, `wrong-type`, `ndarray-wrong-shape`, `inverse-mismatch` (inverse with the wrong number of axes), `no-wcs`, `nested-wcs` (Review Focus 1), `empty`, `comments-only`, `top-scalar`, `top-sequence` (Review Focus 4), `undefined-alias`, `malformed-flow` (`a: [1, 2` then `b: 3`), `bad-indent`, `spectral-frame`, `composite-frame`.

- [ ] **Step 1:** Create the branch in the submodule; write `check_yaml_corpus.c`, the README and `corpus.txt` with the seven copied fixtures only; register the CMake tests.
- [ ] **Step 2:** Build the reference (`cmake --build reference/starlink-ast/build`) and run `check_yaml_corpus --write` then the plain check over the seven rows. Expected: exit 0 on each. A failure here contradicts the design's premise that C reads its own fixtures: stop and report to the user.
- [ ] **Step 3:** Add the hand-written object rows a group at a time, capturing with `--write` and reading each `.native` to confirm it describes what the document says (a row that C reads into the wrong thing is a finding, recorded, and kept as captured).
- [ ] **Step 4:** Add the rejected rows; capture; confirm each `.error` is the error the row's name promises, and rename or re-kind any that is not.
- [ ] **Step 5:** Run `ctest -R yaml_corpus` in the reference build. Expected: all pass.
- [ ] **Step 6:** Commit in the submodule. In the superproject move the pin, copy `fixtures/yaml/` byte for byte, update `DIST_MANIFEST` and `include`, and run the `fixture-mirror` check the CI job runs. Commit.

### Task 2: The `YamlChan` type, attributes, dump and load

**Files:**
- Create: `crates/starlink-ast/src/channel/yamlchan/mod.rs`, `crates/starlink-ast/tests/test_yamlchan.rs`
- Modify: `channel/mod.rs`, `lib.rs`, `serial/mod.rs`, `serial/object_text.rs`, `serial/native_stream.rs`, `tests/serial/main.rs`

**Interfaces:**
- Produces:
  - `pub enum YamlEncoding { Asdf, Native }`, `#[doc(alias)]` for the attribute; `FromStr` accepting `asdf` and `native` in any case, anything else `ErrorCode::Badat`.
  - `pub struct YamlChan` with the constructors `XmlChan` has (`new`, `from_string`, `with_string_sink`, and the source and sink forms), `Clone`, `Default`.
  - `yaml_encoding() -> YamlEncoding` (unset: the default left by the last read, else `Asdf`), `set_yaml_encoding`, `test_yaml_encoding`, `clear_yaml_encoding`.
  - `verbose_read() -> bool`, `preserve_name() -> bool`, each with `set_`, `test_`, `clear_`; both default false.
  - `pub(crate) fn ChannelConfig::yamlchan() -> Self`: `default_indent` 2. Setting Indent outside 1..=10 on a YamlChan is `ErrorCode::Atser` with C's two messages (`yamlchan.c:1797`).
  - `pub(super) default_encoding: Option<YamlEncoding>` on `YamlChan`, written by the reader in Task 5.
  - `AnyObject::YamlChan(Box<YamlChan>)`.
- `Channel::read` and `Channel::write` both return `Err(ErrorCode::Noyaml)` for now, the code C raises when a build cannot perform a YamlChan operation, with the messages `astWrite(YamlChan): Writing is not yet supported by this port.` and `astRead(YamlChan): Reading is not yet supported by this port.` Task 5 replaces the read error; the NATIVE branch of `read` then uses the same code with `astRead(YamlChan): The NATIVE encoding is not yet supported by this port.`

- [ ] **Step 1: Failing tests** in `test_yamlchan.rs`:
  - `attribute_defaults`: new chan; `!test_*` for all three; `yaml_encoding() == Asdf`; `!verbose_read()`; `!preserve_name()`; `config().indent() == 2`.
  - `yaml_encoding_from_text`: `"asdf"`, `"NATIVE"`, `"Native"` parse; `"fits"` is `Badat`. (Ports `test_yamlencoding_attribute`, `testyamlchan.c:240`.)
  - `indent_range`: 1 and 10 accepted; 0 and 11 are `Atser` with message `astSetIndent(YamlChan): Supplied Indent value (11) is illegal for a YamlChan.`
  - `dump_matches_c`: three dumps (nothing set; all three set with `Native`; `Asdf` set) equal C's text. Capture the expected text with a probe by `docs/issues/c-oracle-probe-recipe.md` and paste it into the test; item names and comments are `VerboseRead`, `PreserveName`, `YamlEnc` (`Dump`, `:20774`). (Ports `test_yamlchan_dump`, `:1585`.)
  - `dump_loads_back`: each dump read through a `NativeChannel` gives a `YamlChan` with the same set flags and values.
  - `write_is_an_error`, `read_is_an_error_for_now`.
- [ ] **Step 2:** Run `cargo test -p starlink-ast --test serial test_yamlchan::`. Expected: does not compile.
- [ ] **Step 3:** Implement, following `channel/xmlchan/mod.rs` item for item for the wiring.
- [ ] **Step 4:** Run the tests and `cargo test -p starlink-ast --test meta`. Expected: pass, except the C-docs audit, which Task 9 settles; if it fails now, add the ledger rows in this task.
- [ ] **Step 5:** Commit.

### Task 3: The event layer

**Files:**
- Create: `channel/yamlchan/events.rs`
- Modify: `Cargo.toml` (workspace `saphyr-parser = "0.4"`), `crates/starlink-ast/Cargo.toml`, `channel/yamlchan/mod.rs`

**Interfaces:**
- Produces:

```rust
pub(super) enum YamlEvent {
    StreamStart, StreamEnd, DocumentStart, DocumentEnd,
    MappingStart { anchor: Option<String>, tag: Option<String> },
    MappingEnd,
    SequenceStart { anchor: Option<String>, tag: Option<String> },
    SequenceEnd,
    Scalar { anchor: Option<String>, tag: Option<String>, value: String },
    Alias { anchor: String },
}
impl YamlEvent { pub(super) fn c_name(&self) -> &'static str } // C's YamlEventType text, yamlchan.c:20403

pub(super) struct EventReader<'a> { /* private */ }
impl<'a> EventReader<'a> {
    pub(super) fn new(source: &'a mut dyn Source, verbose: bool) -> Self;
    pub(super) fn next(&mut self) -> AstResult<YamlEvent>;
}
```

- `anchor` is saphyr's anchor number as decimal text; `tag` is handle and suffix joined, which must equal libyaml's resolved tag.
- The reader pulls one source line only when the parser needs more characters, drops empty lines, appends `\n`, and with `verbose` prints the line with `println!`.
- A parser failure is `ErrorCode::Lyaml`, message `astRead(YamlChan): saphyr parse error:` followed on the next line by the parser's message, which already carries the position.
- Events past the end of the stream are `ErrorCode::Inter`.

- [ ] **Step 1: Failing unit tests** in `events.rs`:
  - `events_of_a_small_document`: for the eight-line header-and-body text used in the design's comparison (`#ASDF 1.0.0` … `--- !core/asdf-1.1.0`, `a: &x [1, 2]`, `b: *x`, `...`), the exact event vector, with tag `tag:stsci.edu:asdf/core/asdf-1.1.0`, the sequence's anchor equal to the alias's.
  - `source_is_read_lazily`: a counting `Source` over that text followed by 100 more lines; after the `MappingEnd` of the top mapping is returned, fewer than 12 lines have been pulled.
  - `empty_lines_are_dropped`: a counting check that a block scalar with a blank line reaches the parser without it (assert the scalar's value).
  - `crlf_and_bom`: the same events for the text with `\r\n` endings as delivered by `FileSource`, and with a leading `\u{feff}`.
  - `parse_error_is_lyaml`: `a: [1, 2\nb: 3\n` gives `Lyaml` whose message starts `astRead(YamlChan): saphyr parse error:`.
  - `undefined_alias_is_lyaml`.
- [ ] **Step 2:** Run `cargo test -p starlink-ast --lib yamlchan::events`. Expected: fail to compile.
- [ ] **Step 3:** Implement. Feed saphyr through its character-iterator input from a small iterator that owns the line buffer; convert events in one `match`.
- [ ] **Step 4:** Run the tests. Then build for wasm with the recipe in the memory note on conda (`--target wasm32-unknown-unknown -p starlink-ast`). Expected: both pass.
- [ ] **Step 5:** Commit.

### Task 4: The KeyMap tree

**Files:**
- Create: `channel/yamlchan/tree.rs`
- Modify: `channel/yamlchan/mod.rs`, `crates/starlink-ast/tests/test_nesting_limits.rs`, `PLAN.md` §6

**Interfaces:**
- Consumes: `EventReader`, `YamlEvent`.
- Produces:

```rust
pub(super) struct ReadState {
    pub(super) anchors: KeyMap,
    pub(super) got_wcs: bool,
    pub(super) default_encoding: Option<YamlEncoding>,
    /* depth and alias counters */
}
pub(super) fn read_values(events: &mut EventReader<'_>, state: &mut ReadState) -> AstResult<KeyMap>;
pub(super) const ASDF_CLASS_KEY: &str = "ASDFclass";
pub(super) const ANON_TYPE: &str = "<anonymous>";
pub(crate) const MAX_YAML_NESTING: usize;      // port-only; MAX_NATIVE_NESTING + 1, as MAX_XML_NESTING
pub(crate) const MAX_ALIAS_ENTRIES: usize;     // port-only; total entries copied by aliases in one read
```

- Ported line for line from the C functions in the table above: the five-state check with C's five `expected a …-start event` messages (`ErrorCode::Yaml`); `SortBy=KeyAgeDown` on every mapping's KeyMap; the tag prefixes `tag:starlink.ac.uk:`, `tag:astropy.org:`, `tag:stsci.edu:` setting `default_encoding`; `got_wcs` set when a mapping whose tag starts `tag:stsci.edu:gwcs/wcs-` ends, after which no loop asks for another event; the scalar typing of `ReadYAMLEvent` (`:12414–12456`), using the port's `astChr2Double` (port it into `text.rs` from `reference/starlink-ast/src/` if it is not there yet); `PutIntoKeyMap`'s vector growth and its `PREVIOUS_KEY` bookkeeping.
- Exceeding either limit is `ErrorCode::Yaml` with a message naming the limit.
- The module doc of `yamlchan/mod.rs` gains the paragraph the design calls for: which C fields became `ReadState`, and that an alias copies where C shares.

- [ ] **Step 1: Failing unit tests** in `tree.rs`, each building the tree from text and asserting on the KeyMap:
  - `scalar_typing`: `1.5` double, `3` int, `1e3` int 1000 (no `.`), `True`/`false` byte 1/0, C's bad-value string the bad double, `abc` string.
  - `mapping_keeps_tag_and_order`: keys come back in document order; `ASDFclass` holds the tag; an untagged mapping holds `<anonymous>`.
  - `sequence_becomes_a_vector`, `repeated_key_extends_the_vector`.
  - `alias_copies_the_anchored_entry` for a scalar, a sequence and a mapping.
  - `stops_at_the_wcs`: a counting source; text after the `gwcs/wcs-1.2.0` mapping's last line is never pulled; `got_wcs` is true.
  - `default_encoding_follows_tags`.
  - `state_errors`: a top-level scalar and a top-level sequence give `Yaml` with `Cannot interpret the supplied YAML text: expected a mapping-start event.`
  - `alias_bomb_is_refused`: ten anchors, each a sequence of ten aliases to the one before; `Yaml`, returned in under a second.
- [ ] **Step 2:** Add to `test_nesting_limits.rs` a document nested `MAX_YAML_NESTING + 1` deep (error) and one at the limit (reads).
- [ ] **Step 3:** Run; expect failure. Implement. Run; expect pass.
- [ ] **Step 4:** In `test_yamlchan.rs`, `binary_trailer_through_a_file_source`: `fixtures/yaml/binary-trailer.asdf` through `FileSource` builds its tree without error.
- [ ] **Step 5:** Record both limits in `PLAN.md` §6 as port-only. Commit.

### Task 5: ASDF foundation: classes, values, frames, the WCS, and the corpus test

**Files:**
- Create: `channel/yamlchan/asdf/{mod,class,values,frames}.rs`, `crates/starlink-ast/tests/test_yamlchan_corpus.rs`
- Modify: `channel/yamlchan/mod.rs` (`read`), `tests/serial/main.rs`

**Interfaces:**
- Consumes: `read_values`, `ReadState`.
- Produces:

```rust
// asdf/mod.rs
pub(super) struct AsdfReader<'a> { pub(super) preserve_name: bool, /* ref-map cache when Task 7 needs it */ }
pub(super) fn yaml_to_ast(r: &mut AsdfReader<'_>, km: &KeyMap, enc: YamlEncoding) -> AstResult<AnyObject>;
pub(super) fn read_transform(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<Box<dyn Mapping>>;
// asdf/class.rs
pub(super) fn get_asdf_class(km: &KeyMap) -> Option<&str>;      // tag with its prefix stripped, as C
pub(super) fn is_a(km: &KeyMap, class: &str) -> AstResult<bool>;
pub(super) fn get0_a(km: &KeyMap, key: &str, optional: bool, class: Option<&str>) -> AstResult<Option<KeyMap>>;
// get0_c, get0_d, get0_i, get1_a, get1_c, get1_d, get1_i likewise, with C's parameters
```

- The class-test table reproduces `MAKE_TEST` exactly: schema, class, major, and the minor rule. Note the two macros differ: the first (`:5961`) rejects `minor > Minor` while its message says "should be at least"; the second (`:6086`) rejects `minor < Minor`. Port each as written and add a line to `docs/issues/c-library-quirks.md` naming the first as mirrored.
- `YamlChan::read`: fresh `ReadState`; `read_values`; then the encoding rule of `YamlToAst` (`:20474`): if YamlEncoding is unset, set it to the read's default; `Native` returns the `Noyaml` error of Task 2; `Asdf` walks the top-level entries, and vector elements, for the first `wcs`. No match is `ErrorCode::Notmp`, `astRead(YamlChan): No suitable object was found in the supplied YAML text`.
- `read_transform` in this task dispatches every class to its reader, with each reader not yet ported returning `ErrorCode::Inter` "not yet ported"; it applies the `name` rule (`Ident` with PreserveName, else `ID`). `identity` is ported here so a WCS can be read end to end.
- The corpus test:

```rust
/// Rows the readers of later tasks will pass. Must be empty when Task 7 ends.
const NOT_YET_PORTED: &[(&str, &str)] = &[ /* (row, "Task 6" | "Task 7") */ ];
/// Rows that cannot match C, each with its reason; counted in PLAN.md §6.
const YAML_EXCLUDED: &[(&str, &str)] = &[];
#[test] fn object_rows_read_to_c_dumps();        // every object row not listed
#[test] fn listed_rows_still_fail();             // every listed row must fail; a pass is an error naming the row
#[test] fn every_row_has_its_files();            // corpus.txt and the directory agree
```

- [ ] **Step 1:** Write `test_yamlchan_corpus.rs` with every object row that needs more than `identity` in `NOT_YET_PORTED`. Run. Expected: `object_rows_read_to_c_dumps` fails.
- [ ] **Step 2:** Port `class.rs` with unit tests for `is_a` on each version error (`Basdf`, C's four messages) and for each getter's absent, wrong-type and wrong-class outcomes (`Byaml`).
- [ ] **Step 3:** Port `values.rs` with unit tests: ndarray from nested sequences and from a flat sequence (one dimension, per the `30-SEP-2026` history entry), ndarray with no `data`, quantity units, each time format.
- [ ] **Step 4:** Port `frames.rs`, `yaml_to_ast`, the `read_transform` dispatch and `identity`.
- [ ] **Step 5:** Add to `test_yamlchan.rs`: `nested_wcs_is_not_found` (Review Focus 1: `rejected/nested-wcs.asdf` gives `Notmp`); `encoding_default_is_set_by_a_read` (after reading an ASDF document `test_yaml_encoding()` is true); `preserve_name_selects_ident`.
- [ ] **Step 6:** Run `cargo test -p starlink-ast --test serial test_yamlchan`. Expected: pass, the frame and value rows of the corpus included. Commit.

### Task 6: The transforms with no child transform

**Files:**
- Create: `channel/yamlchan/asdf/simple.rs`
- Modify: `asdf/mod.rs` (dispatch), `tests/test_yamlchan_corpus.rs` (`NOT_YET_PORTED`)

**Interfaces:**
- Consumes: `AsdfReader`, the getters, `read_ndarray`, `read_sequence`, `get_quantity`.
- Produces: `pub(super) fn read_<class>(…) -> AstResult<Box<dyn Mapping>>` for the fourteen readers of the table, each with C's parameters; `read_sky_projection(km, in_unit, out_unit)` covering every projection class of the `MAKE_TEST` table.

- [ ] **Step 1:** Remove this task's rows from `NOT_YET_PORTED`. Run the corpus test. Expected: those rows fail in `object_rows_read_to_c_dumps`.
- [ ] **Step 2:** Port the readers one at a time in the order of the table; after each, run the corpus test and see its row pass. For any row that differs from C's dump only in structure, read the C constructor calls again before touching anything else (H2); for a numeric difference beyond the comparator's allowance, stop at the second attempt (stop signal 3).
- [ ] **Step 3:** Add to `test_yamlchan.rs` the read-only C tests these readers enable, asserting the same values the C asserts: `rotate_sequence_3d` (`testyamlchan.c:939`), `quantity` (`:1332`), `transforms_1d` (`:1372`), `transforms_2d` (`:1405`), `time_equinox` (`:1289`).
- [ ] **Step 4:** Run `cargo test -p starlink-ast --test serial test_yamlchan`. Expected: pass. Commit (one commit per reader group is fine).

### Task 7: The transforms with children, the polynomials and the explicit inverse

**Files:**
- Create: `channel/yamlchan/asdf/compound.rs`
- Modify: `asdf/mod.rs`, `tests/test_yamlchan_corpus.rs`

**Interfaces:**
- Consumes: everything above.
- Produces: `read_compose`, `read_concatenate`, `read_divide`, `read_fix_inputs`, `read_poly(r, km, is_ortho)`, `read_polynomial`, `read_ortho_polynomial`, `read_fitswcs_imaging`; the `inverse` handling of `read_transform` (`:11625` on): the axis-count check with C's `Byaml` message, `Invert` of the inverse, two PermMaps folded into one, two PolyMaps folded into one, otherwise the TranMap.

- [ ] **Step 1:** Remove the remaining rows from `NOT_YET_PORTED`; run; expect those rows to fail.
- [ ] **Step 2:** Port the readers in the order above, then the inverse handling, running the corpus test after each. `read_poly` includes the one-input and separable forms and the guards of the `8-APR-2026`, `22-APR-2026` and `30-SEP-2026` history entries; port the guards as C has them.
- [ ] **Step 3:** Delete the "not yet ported" arm of the dispatch; the fall-through is C's `Byaml` message "The '%s' class of ASDF transform is not currently supported by AST."
- [ ] **Step 4:** Add to `test_yamlchan.rs`: `ndarray_without_data` (`testyamlchan.c:1163`), the read halves of `imaging_wcs` (`:352`, with `check_imaging_wcs`'s assertions) and `fitswcs_imaging` (`:1582`, with `check_fitswcs_imaging`'s), and `asdf_header` (`:272`) as far as its read.
- [ ] **Step 5:** Run. Expected: `NOT_YET_PORTED` is empty and deleted with its companion's use of it; every object row passes or sits in `YAML_EXCLUDED` with a reason and a `PLAN.md` §6 count. Commit.

### Task 8: Refusals, hardening and the remaining C tests

**Files:**
- Modify: `tests/test_yamlchan_corpus.rs`, `tests/test_yamlchan.rs`, `tests/test_corruptinput.rs`, `PLAN.md` §6
- Create: a fuzz or mutation test (builder's choice of tool) under `crates/starlink-ast/tests/` or as a `#[test]` with a fixed seed

**Interfaces:**
- Produces:

```rust
/// Rejected rows whose message is the parser's own, compared by code alone.
const YAML_PARSER_MESSAGE_RELAXED: &[&str] = &["undefined-alias", "malformed-flow", "bad-indent" /* and any other Lyaml row */];
#[test] fn rejected_rows_fail_as_c_does();   // code and message exactly; listed rows by code only
#[test] fn relaxed_rows_are_parser_errors(); // every listed row's .error names AST__LYAML, and no unlisted row's does
```

- [ ] **Step 1:** Write the two tests. Run. Fix each mismatch in the reader that issues the message, by reading the C again. A row where the port succeeds and C fails, or the reverse, because the two YAML parsers disagree on the document, goes to `YAML_EXCLUDED` with the reason, a companion assertion, and an entry in `docs/issues/c-library-quirks.md`.
- [ ] **Step 2:** `parser_error` in `test_yamlchan.rs` (`testyamlchan.c:1761`): the C document, `Lyaml`, message starting `astRead(YamlChan): saphyr parse error:`.
- [ ] **Step 3:** Port the YamlChan part of `test_documents` (`testcorruptinput.c:1385–1505`, the mapping that repeats a long key) into `test_corruptinput.rs` and update that file's header comment.
- [ ] **Step 4:** The mutation run: for each corpus document, a fixed-seed set of byte deletions, duplications and line swaps (at least 200 per document); every read returns `Ok` or `Err`, none panics. If a panic is inside `saphyr-parser`, save the input, stop, and report to the user.
- [ ] **Step 5:** Run the whole `serial` and `meta` programs. Commit.

### Task 9: Documentation, ledger, tracker

**Files:**
- Modify: `channel/yamlchan/mod.rs` and `channel/mod.rs` (docs), `docs/audits/c-docs/ledger.tsv` (rows 587–591), `CHANGELOG.md`, `PLAN.md`, `docs/issues/c-library-quirks.md`, `crates/starlink-ast/tests/test_yamlchan.rs` (header), the spec if the build corrected it

- [ ] **Step 1:** Module and item docs: what a YamlChan reads, the supported ASDF classes (the lists of `yamlchan.c:20716–20734`, reworded for Rust), that the WCS must be at the top level of the document, that writing and the NATIVE encoding are not yet available, and the `Channel::read` paragraph. `#[doc(alias)]` on every item mapped from C.
- [ ] **Step 2:** Ledger: flip `YamlChan`, `VerboseRead`, `PreserveName`, `YamlEncoding` from `not-ported` to the status the other partly ported classes use; leave `astYamlChan` as the other Channel constructors' rows are. Run `cargo test -p starlink-ast --test meta test_c_docs_audit`. Expected: pass.
- [ ] **Step 3:** `CHANGELOG.md` under `Unreleased`, Added: `YamlChan` reads ASDF; state the two things that return errors.
- [ ] **Step 4:** `PLAN.md`: the `testyamlchan.c` row lists the ported tests and the waiting ones by name (`tansip`, `lsst`, `native_encoding`, `sphmap`, `divide`, `affine`, `chebymap`, `constant_polynomial`, `earthlocation`, `fitswcs_imaging_handbuilt` round trips, and the write halves); §1 adds YamlChan to the attribute-strings row; §6 marks KeyMap-or-Node decided for YamlChan, counts the relaxations and the two port-only limits, and records the two temporary divergences (write, NATIVE read) with the project that removes each; the absent-classes sentence near line 416 and the `yamlchan.c` sync rows near 547 and 563 are brought up to date.
- [ ] **Step 5:** If any statement of the spec proved wrong, add a dated "Revision, after the implementation" paragraph at its top, as the XmlChan design has.
- [ ] **Step 6:** Run the full gates: `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test -p starlink-ast`, `cargo doc`, the wasm build, and `ctest -R yaml_corpus` in the reference build. Expected: all pass. Commit.

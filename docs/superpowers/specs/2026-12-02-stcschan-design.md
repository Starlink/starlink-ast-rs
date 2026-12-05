# StcsChan design

Status: approved by the user 2026-12-02 after the builder check, and revised the same day when upstream fixed the C defects the check found and the corpus decision below was made.
The first of four sequenced projects that close the text-channel gap: StcsChan (this document); the browser STC-S and MOC page; XmlChan in its NATIVE and QUOTED formats; and the IVOA STC-X reader (XmlChan's IVOA format).
Each later project gets its own design when its turn comes; "Later projects" below records what has been decided about them so far.
Branches: `u/timj/sync-c-37f52a20` for stage 0, then one per stage, `u/timj/stcschan-1-read`, `u/timj/stcschan-2-write`, `u/timj/stcschan-3-demos`.
Related: the port design, [`2026-04-20-rust-port-design.md`](2026-04-20-rust-port-design.md) ("Channel / Plot split"); the KeyMap design, [`2026-08-06-keymap-port-design.md`](2026-08-06-keymap-port-design.md) ("Deferred decisions"); the MocChan port, the template for a Channel subclass (`crates/starlink-ast/src/channel/mocchan.rs`); `PLAN.md` §5 (the two StcsChan halves of upstream fixes) and §6 (KeyMap or Node).

## Intent

Port `stcschan.c` so that an IVOA STC-S description reads to the Region the C library makes of it, with the C library's warnings, and a Region writes as the STC-S text the C library writes, byte for byte.
StcsChan is one of the three Channel classes with no Rust counterpart, and the one with no dependency on anything else unported: every Frame, Region and KeyMap operation it calls exists.
Porting it unblocks `teststcschan.c`, the StcsChan halves of two upstream fixes already in the pinned C, the five `stcschan-demo*.c` programs, and the guide's STC-S section, and it is the foundation of the browser page that follows.

## Goals

- `StcsChan`, a `Channel` with the attributes StcsArea, StcsCoords, StcsProps and StcsLength, the C library's defaults, and C's reading and writing rules: a read returns the AstroCoordsArea Region, the AstroCoords PointList, the properties KeyMap, or a KeyMap holding those of them that are wanted; a write accepts a Region or a KeyMap and produces C's text, split at StcsLength and indented as C indents.
- Every error and warning the C reader and writer can issue, with C's text and C's ReportLevel level, so that `warnings()` and the error of a bad document match the C library.
- The StcsChan's own Native dump and load byte for byte with C (`StcsArea`, `StcsCoords`, `StcsProps`, `StcsLen`).
- The two upstream fixes whose StcsChan halves wait in `PLAN.md` §5: `dbd9bc94` (a property value is formatted within its buffer however many Digits the Frame asks for) and `f38b4a9e` (a position angle far out of range is reduced with `fmod` before the one-turn loops).
- C's behavior at `37f52a20`, which includes Starlink/ast PR 122: a PositionInterval reads, an all-sky Region writes as `AllSky`, an unsupported spatial unit is an error that names the unit, a Region whose first axis value is undefined is refused with a warning, and the KeyMap made for a negated Region is freed; upstream's `test3` is ported beside `test1` and `test2`.
- The five demonstration programs as cargo examples that compile under `cargo test`, each also exercised by a test against the sample documents.
- A corpus of STC-S documents constructed here, in the shared fixture tree: for each document, the Region it reads to as a Native dump, the properties KeyMap, the warnings, the error for a document the reader rejects, the STC-S text written back, and for a spatial ICRS document the MOC the CDS `moc` crate builds from the same text.
  The port is held to the corpus by a test with no skip mode, the corpus is validated against the CDS `stc-s` and `moc` crates, and the same files are copied to C with a C test program that must pass on them ("Tests and gates", item 2).
- The documentation that goes with a ported class: module and item docs with `#[doc(alias)]` for every C name, the guide section "Reading and writing STC-S descriptions (StcsChans)", the ledger rows flipped from `not-ported`, a `CHANGELOG.md` entry, and the `PLAN.md` rows.

## Non-goals

- XmlChan, YamlChan, and the browser page: later projects.
- The CDS `stc-s` crate, or any other parser not ported from `stcschan.c`, as the reader (see "Approaches considered").
  The CDS `stc-s` and `moc` crates are dev-dependencies that validate the corpus, as `cdshealpix` validates the Moc tests today, and are not linked into the library.
- A typed Rust struct for the read result in place of C's polymorphic Object: `Channel::read` returns an `AnyObject`, as every Channel does, and a typed convenience can be added later without breaking anything.
- What C does not support: the `Convex` identifier, multiple intervals within one interval sub-phrase, the `LOCAL` time scale, reference positions (ignored with a warning, as in C), space velocity sub-phrases, error ranges.
- Attribute strings (`starlink_ast::attributes`) for the four attributes.
  The layer covers FitsChan and no other Channel today, so StcsChan joins MocChan in waiting for the C-ABI shim, which needs both; `PLAN.md` §1 gets the row.
- The C-ABI shim's `astStcsChan`.

## Anti-goals

- A tokenizer or grammar that is not `GetNextWord` and `ReadProps`.
  C's reader is a flat word stream with keyword dispatch, case-insensitive except for unit strings, and every message quotes the words around the one that failed (`ContextFragment`).
  A grammar that merely accepts the same documents gives different messages for different failures and accepts or rejects different malformed documents; the hardening tests compare both with C.
- A second model of the properties.
  The properties KeyMap is C's parse state and C's public result, and C's writer consumes it directly.
  Typed structs mirrored into a KeyMap at the boundary would be a construction shape C does not have (`docs/porting-hazards.md` H2).
- A tolerance, threshold or iteration count with no analogue in `stcschan.c` (CLAUDE.md, stop signal 1).
- A comparator that normalizes whitespace, line breaks or number formatting in the STC-S text.
  The output is compared line for line, so that StcsLength splitting and Indent nesting stay falsifiable.
- A skip mode in the corpus test.
  A case that cannot yet be compared goes in a named exclusion list with a reason and a companion test that fails when it starts passing, and `PLAN.md` §6 counts it.

## Background

### The C class

`stcschan.c` is 8,849 lines, about 3,000 of code.
Its text format is STC-S version 1.30 as the class documentation describes it.
The class overrides `Read`, `Write`, `GetIndent` and `Dump` and adds four attributes; everything else is a private helper.
No generic driver calls back into it through the vtab, so there is no architecture seam to keep: every helper ports as a module-private function.

Attributes and defaults:

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| StcsArea | bool | 1 | a read returns the AstroCoordsArea as a Region |
| StcsCoords | bool | 0 | a read returns the AstroCoords as a PointList |
| StcsProps | bool | 0 | a read returns the properties KeyMap |
| StcsLength | int | 70 | the longest line a write produces; a negative value is stored as 0 (`stcschan.c:7945`) |
| Indent | int | 0 unless set | `GetIndent` (`stcschan.c:1197`) returns 0 for an unset Indent, where Channel's default is 3 |

**Reading** is two passes.
`GetNextWord` (`stcschan.c:1236`) returns the words of the source text across line breaks, keeping a `WordContext` from which `ContextFragment` quotes the neighborhood of a word in a message.
`ReadProps` (`stcschan.c:3512`) walks the words by keyword and fills a KeyMap of raw, uninterpreted property values: up to four entries, `TIME_PROPS`, `SPACE_PROPS`, `SPECTRAL_PROPS` and `REDSHIFT_PROPS`, each a KeyMap keyed by the STC-S words (`ID`, `TIMESCALE`, `REFPOS`, `START`, `STOP`, `FRAME`, `FLAVOUR`, `FILLFACTOR`, `UNIT`, `ERROR`, `RESOLUTION`, `SIZE`, `PIXSIZE`, `VELOCITY`, `DOPPLERDEF`, `TYPE`, `CENTRE`, `RADIUS`, `LOLIMIT`, `HILIMIT` and the shape arguments), with `ReadSpaceArgs` (`stcschan.c:4813`) for the spatial shapes and compound regions.
`Read` (`stcschan.c:2521`) then interprets that KeyMap: a TimeFrame with the time scale (TDT and ET become TT, IAT becomes TAI, TEB becomes TDB, each with a warning; `nil` or none defaults to TAI with a warning), a SkyFrame from `FRAME`, a SpecFrame from the unit and `REFPOS`, a redshift SpecFrame from `TYPE` and `DOPPLERDEF`; an Interval, Box, Circle, Ellipse, Polygon, PointList, NullRegion or CmpRegion for each sub-phrase, through `MakeSpaceRegion` (`stcschan.c:1959`), `BoxCorners` (`:536`) and `SinglePointList` (`:5526`), each given its uncertainty from `ERROR` by `SetUnc` (`:5415`) and its fill factor; the sub-phrases joined into a Prism in the order time, space, spectral, redshift and simplified.
What a read returns (`stcschan.c:3455-3490`): with exactly one of StcsArea, StcsCoords and StcsProps set, that Object; with more than one, a KeyMap with entries `AREA`, `COORDS` and `PROPS` for those wanted and present; with none, the error AST__ATTIN.

**The properties KeyMap is public API, not an implementation detail.**
A Region has no home for most STC-S metadata: it carries geometry, Frame attributes, an uncertainty (STC-S `Error`) and `FillFactor`, and nothing for `Resolution`, `Size`, `PixSize`, `ID`, the reference position or the unit words.
Reading a Region and writing it back would drop all of those.
The class documentation promises that any Object `astRead` returns can be handed straight back to `astWrite`, and that holds only because the KeyMap carries the rest: `Write` takes from `PROPS` every property the Regions cannot determine.
`teststcschan.c`'s second test checks exactly this round trip.
This settles the `PLAN.md` §6 question "KeyMap or Node" for StcsChan: KeyMap, by C's API.

**Writing** (`Write`, `stcschan.c:6013`) accepts a Region, taken as the AstroCoordsArea (or the AstroCoords, when it is a single point), or a KeyMap holding `AREA` and `COORDS` Regions and a `PROPS` KeyMap, or a KeyMap that is itself the properties (one with a `TIME_PROPS`, `SPACE_PROPS`, `SPECTRAL_PROPS` or `REDSHIFT_PROPS` entry).
A KeyMap entry of the wrong class, or a KeyMap with nothing to write, is a level-1 warning and nothing is written.
`COORDS` is mapped into the Frame of `AREA` first.
`WriteRegion` (`stcschan.c:6442`) describes a Region sub-phrase by sub-phrase: a Prism is split by Frame class into its time, space, spectral and redshift parts; a CmpRegion is listed with `astCmpRegionList` and written as `Union`, `Intersection` or `Difference` with parentheses, a negated Region as `Not`; each shape is written from its parameters (`astCirclePars`, `astEllipsePars`, the Box corners, the Polygon vertices, the PointList points, an Interval's bounds), with the position angle of an Ellipse or Box brought into range (the `f38b4a9e` fix).
`GetRegionProps` (`stcschan.c:1428`) and `PutRegionProps` (`:2317`) fill the properties from the Region (frame, reference position, flavor, unit, fill factor, error from the uncertainty), `StoreTimeProp` (`:5799`) formats a time with a TimeFrame whose Format is `MJD %.Nf`, `JD %.Nf` or `iso.NT`, and `WriteProps` (`stcschan.c:6240`) writes the words from the KeyMap in C's order, breaking lines at StcsLength and indenting nested regions by three spaces per level when Indent is non-zero, through `AddItem` (`:399`).
`FormatValue` (`:1003`) and `GetFmt` (`:1055`) format numbers with the Frame's Digits within a bounded buffer (the `dbd9bc94` fix).

`Dump` (`stcschan.c:7957`) writes the four attributes when set, the last under the key `StcsLen` with the comment "STC-S buffer length".

Messages: 59 `astError` and 60 `astAddWarning` calls, 56 of the warnings at level 1 and 4 at level 2.

### Defects found in the C, fixed upstream

The builder check of this design found three defects in `stcschan.c` at the pin of the time, `51123135`, none reached by `teststcschan.c`; each was verified against the source and reproduced against the reference build, and reported in [`docs/reports/2026-12-02-stcschan-c-defects.md`](../../reports/2026-12-02-stcschan-c-defects.md).

1. A PositionInterval could not be read: `ReadSpaceArgs` stored the upper limits under `DLOLIMIT` a second time, never under `DHILIMIT`, so every document with a PositionInterval failed with AST__MPKER, and C could not read the STC-S it writes for a Box or an Interval.
2. AllSky could not be written: `GetRegionProps` tested `Negated` before its negated-NullRegion branch, so the only branch that writes `AllSky` was dead and a negated NullRegion was refused as an unsupported NullRegion.
3. The "Unsupported units" error in `Read` formatted a fragment from a `WordContext` that `Read` never initialized, which usually crashed.

The user chose to fix the C rather than mirror it.
Starlink/ast PR 122 (merged as `37f52a20`, 2026-12-02) fixes all three and two more found while fixing them: `GetRegionProps` wrote through a NULL pointer when a Region's first axis value was undefined, and now refuses the Region with a warning naming the undefined lower limit; and the KeyMap it made for a negated Region leaked.
The "Unsupported units" message now names the unit only, with no document fragment.
PR 122 also adds `test3` to `teststcschan.c`, nine documents and the checks described under "The C tests and demonstrations".
Stage 0 of this project moves the pin to `37f52a20`, and the port follows that source.

### What exists in the Rust port

- `Channel` (trait), `ChannelBase` (source and sink, line reading with a put-back, warnings, dump and load of the Channel parts), `ChannelConfig` (with per-class defaults `default_skip` and `default_full`), and `MocChan` as the template for constructors, attributes, `Channel` and `Serializable`.
- `KeyMap`, complete, with object entries (`put_0a`, `get_0a`) and `AnyObject::KeyMap`.
- Every Region class the reader builds (`Interval`, `BoxRegion`, `Circle`, `Ellipse`, `Polygon`, `PointList`, `NullRegion`, `CmpRegion`, `Prism`) and every operation the writer needs: `get_region_bounds`, `region_points`, `get_unc` and `set_uncertainty`, `reg_cmp_region_list`, `circle_pars`, `ellipse_pars`, `reg_centre_query`, `region_base_box`, `map_region`, `negate`, `fill_factor`, `pick_axes`.
- `TimeFrame::unformat` reads ISO date and time strings; `set_format_str` accepts `iso.NT`, `MJD %.Nf` and `JD %.Nf`; `SkyFrame`, `SpecFrame` and `TimeFrame` have typed setters for every attribute the reader sets.
- `AnyObject` carries every Region class, `KeyMap`, and the three Channels.
- `Moc`, with `set_max_order`, `add_region`, `get_cell` and `get_moc_string`, and `cdshealpix` as a dev-dependency that validates the Moc tests.
  On crates.io, the CDS `stc-s` crate (0.1.0) parses STC-S to a syntax tree, and the CDS `moc` crate (0.19) depends on it and builds a MOC from an STC-S string with `U64MocStore::from_stcs(depth, delta_depth, text)`, accepting only ICRS, Spher2 and degrees, ignoring the time, spectral and redshift sub-phrases, reading `Difference` as a symmetric difference and allowing self-intersecting polygons.
- Fixtures: `tests/fixtures/programs/teststcschan/stcschan-test1-doc3.ast` and `-props.ast` are mirrored; upstream's `stcs-ex1.txt` (the sample document the demos read) is at the C repository's root and not yet mirrored.
- The ledger has the six StcsChan rows (`class`, four `attribute`, `function astStcsChan`) as `not-ported`; the guide README has section 15424 as "dropped: StcsChan is not ported".

### The C tests and demonstrations

`teststcschan.c` (converted upstream from `teststcschan.f`) has two tests over six in-memory documents.
`test1`: a document with a stray word gives AST__BADIN; a document with an unknown keyword spelling gives four warnings and a 4-axis Prism whose labels, units and bounds are checked (the time bound formatted as `iso.2`); the full document reads equal to `stcschan-test1-doc3.ast`, and with StcsCoords and StcsProps set returns a KeyMap whose `AREA` equals it and whose `PROPS` equals `-props.ast`; a document with a compound region is written back with Indent 1 and its 18 lines are checked; a Union document's bounds and the transformation of seven points through it as a Mapping are checked.
`test2`: an Ellipse with a Circle uncertainty in an ICRS SkyFrame is written at StcsLength 60 as two exact lines; the full document read with StcsCoords and StcsProps is written back as nine exact lines, with its `Resolution`, `Size` and `PixSize` intact.
`test3` (PR 122, no Fortran counterpart), over nine more documents: a PositionInterval reads to a Box with the given bounds, with and without a `fillfactor`; a Box and an Interval each write as `PositionInterval ICRS TOPOCENTER 10 20 30 40` and read back to the same bounds; AllSky reads to a negated NullRegion and writes back as `AllSky ICRS TOPOCENTER` with no warning, keeping its fill factor; AllSky inside a Union reads as the whole sky, because the read Region is simplified, while a Union built directly writes its all-sky component inside the Union; a negated Circle still writes through `Not`; a plain NullRegion is refused with its warning; a Circle or a PositionInterval in metres is an error, not a crash; a Circle in arcsec scales its radius; an Interval with an undefined lower limit, built directly or read from a TimeInterval over the whole sky, is refused with a warning naming the undefined lower limit.
`testcorruptinput.c`'s `test_documents` writes a Circle whose SkyFrame has `Digits=300` through a StcsChan and expects success (the `dbd9bc94` fix); `test_corruptinput.rs` records that this part was left out for want of the class.

The five `stcschan-demo*.c` programs (1,548 lines, kept out of the C distribution and absent from SUN/211) read `stcs-ex1.txt`-style files: demo 1 tests a position for inclusion; demo 2 writes the STC-S of the area a FITS header covers; demo 3 draws a header's grid with PGPLOT and the STC-S region's border over it; demo 4 tests two descriptions for overlap; demo 5 rewrites one description in the coordinate system of another.
Each reports the Channel's warnings.
None sets StcsCoords or StcsProps.

## Approaches considered

1. **Straight port of `stcschan.c` onto `ChannelBase` and `KeyMap`** (chosen).
   The word tokenizer, the properties KeyMap with C's keys, the interpretation into Frames and Regions with C's warnings, and the writer from a Region or KeyMap, each ported function for function.
   Trade-off: it carries C's KeyMap-based internal state into Rust, which is less typed than it could be; it gains C's exact messages, C's acceptance of malformed documents, and a writer that consumes what the reader produces.
2. **Typed internal structs, KeyMap only at the boundary.**
   More idiomatic inside, but the `PROPS` KeyMap is public API that users may edit between read and write, and C's writer reads it directly, so the structs would be a second model of the same data mirrored both ways, and a construction shape C does not have.
3. **The CDS `stc-s` crate** (`stc-s` 0.1.0, December 2023, one release, nine commits, "still has to be tested thoroughly", required dependencies `nom`, `serde` and `serde_json`).
   It parses the shapes AST supports (AllSky, Circle, Ellipse, Box, Polygon, Convex, Position, PositionInterval, the compounds, time, spectral and redshift), to a grammar following the STC-S note with the TAP standard's changes.
   Its syntax tree would be converted back into C's KeyMap and C's warnings re-derived from it, saving nothing, and the hardening comparisons of error paths with C would be against a parser that is not C's.

## Design

### Module and type

`crates/starlink-ast/src/channel/stcschan.rs`, with submodules if the builder finds the file unwieldy (`stcschan/words.rs` for the tokenizer, `stcschan/read.rs`, `stcschan/write.rs`), all private.
`pub struct StcsChan` is re-exported from `starlink_ast::channel` and the crate root, as `MocChan` is.
It is `Debug`, `Clone` and `Default`; `AnyObject` derives `Clone`, so every variant must.

Constructors and plumbing as `MocChan`'s: `new`, `from_string`, `with_string_sink`, `from_file`, `to_file`, `into_string`, `set_source`, `set_sink`, SourceFile, SinkFile, Ident and Id.

### Attributes

Typed accessors in the four-method pattern (get, set, test, clear), each with its `#[doc(alias)]`:

- `stcs_area() -> bool`, default true.
- `stcs_coords() -> bool`, default false.
- `stcs_props() -> bool`, default false.
- `stcs_length() -> i32`, default 70; `set_stcs_length` stores a negative value as 0, as C does.

Indent: `ChannelConfig` gains a `default_indent: i32` beside `default_skip` and `default_full`, 3 for every Channel but 0 for a StcsChan, set by a `ChannelConfig::stcschan()` constructor as `fitschan()` sets the FitsChan defaults.
`ChannelConfig::indent` reads it.
This is the only change to the shared Channel code.

### `Channel`

`read` ports `Read` with its two passes and its result rules.
It returns `Ok(Some(AnyObject))`: the Region (any Region variant), the `PointList`, or `AnyObject::KeyMap`.
When none of the three attributes is set, C still reads and interprets the whole document, with its warnings and errors, and reports AST__ATTIN only at the end when it finds nothing is wanted (`stcschan.c:3455-3490`); so a malformed document gives AST__BADIN whatever the attributes, and the port does the same.
`Ok(None)` is returned when the source is exhausted before any word: C's `ReadProps` then returns an empty KeyMap, no sub-phrase Region is made, and `Read` returns NULL without an error (`stcschan.c:3455-3470`).
Every `astError` and `astAddWarning` in the C reader is ported with its text and level; warnings go through `ChannelBase`'s existing warning store, which already applies ReportLevel.

`write` ports `Write`, `WriteRegion`, `GetRegionProps`, `PutRegionProps`, `StoreTimeProp`, `WriteProps`, `AddItem`, `FormatValue`, `GetFmt` and the `f38b4a9e` angle reduction.
It accepts `&AnyObject` and returns 1 when it wrote, and 0 with C's warning when the object is not a Region or KeyMap or when a KeyMap holds nothing to write.
Lines are built as C builds them and passed to `ChannelBase::write_line`, then flushed.

`warning_texts`, `warnings`, `config`, `config_mut` and `register_intra` as `MocChan`'s.

### The properties KeyMap

The KeyMap tree is C's, key for key: the four `*_PROPS` entries, each holding the STC-S words as keys, string values for words (`MapPut0C`, `stcschan.c:2195`), double values where C stores doubles (`MapPut0D`, `:2256`), vector values where C stores lists (`astMapPut1D`), with the comments C attaches.
No typed struct stands between the tokenizer and the KeyMap or between the KeyMap and the writer.
The order of keys in a KeyMap written to a Native dump is `KeyMap`'s concern, already settled by its design.

### Native dump and load

`Serializable` for `StcsChan`: `to_node` writes the Channel parts then `StcsArea`, `StcsCoords`, `StcsProps` and `StcsLen` with C's comments when set; `from_node` reads them through the setters.
`AnyObject::StcsChan(Box<StcsChan>)` joins the enum, which also makes it a `Channel::read` result and a KeyMap entry.
The Channel dump oracle test (`test_channel_dump_oracle.rs`) gets StcsChan cases with each attribute set and unset.

### Demonstrations

`crates/starlink-ast/examples/stcschan_demo1.rs` to `stcschan_demo5.rs`, following `examples/fits_wcs.rs`: a doc header giving the usage and what the program does, the public API only, no new dependencies.
Demo 3 draws through `SvgGrf` to a file named on the command line in place of a PGPLOT device; it adds the region to the Plot and draws its border with `Plot::draw_region_outline`, which is the port of `astBorder` over a Region.
The FITS headers demos 2 and 3 read are the `.head` fixtures already in the tree.

A `demos` module in the StcsChan test file runs the core of each demo against the sample documents and asserts its result: demo 1's inside and outside verdicts for given positions, demo 2's STC-S lines for a named header, demo 3's SVG element count and the overlap verdict it prints, demo 4's overlap code for two documents, demo 5's rewritten lines.
Cargo compiles the examples under `cargo test` but does not run them, and there is no supported way to run an example binary from a test, so the tests repeat each demo's few core calls.

### Tests and gates

1. `tests/test_stcschan.rs`, ported from `teststcschan.c` (`test1`, `test2`, `test3`) with the documents in the source, in the `regions` area program beside `test_mocchan.rs`; `PLAN.md`'s tracker row for `teststcschan.c` flips to ported.
2. The corpus, `tests/fixtures/stcs/` in the shared fixture tree (`ast_tester/fixtures/stcs/` upstream), one document per `<name>.stcs` file beside the files the port and C are both held to, indexed by `corpus.txt`, one row per document (`<name> moc=<order>|moc=- stcs=yes|no|- [indent]`, where `stcs=-` marks a row the `stc-s` crate has not checked yet):
   - `<name>.native`, the Native dump of what the document reads to with StcsArea, StcsCoords and StcsProps all set, so a KeyMap holding `AREA`, `COORDS` and `PROPS` where the document has them and the coordinates are checked along with the area, compared as text by the corpus test's `corpus_text_eq`: the files are captured on Linux x86_64, where they are byte for byte the C library's dumps and the comparison is exact, and elsewhere the lines and their single-space-separated tokens must be the same, a numeric token may differ within libm rounding (`tests/common`'s `within_libm_rounding`) and every other token is exact, so white space, trailing spaces included, is compared everywhere, since the dumps hold values that pass through libm: the Epoch of a time scale conversion, Box corners from `offset2` and `intersect` on a SkyFrame, uncertainty Boxes from `distance`, `offset` and `ax_distance`; C's checker `check_stcs_corpus.c` compares every numeric token by `astEQUAL` on every platform, and the Rust checker's adoption of that rule is the open row in `PLAN.md` §5;
   - `<name>.props.native`, the Native dump of the properties KeyMap read with StcsProps alone, compared the same way;
   - `<name>.warnings`, the warnings at ReportLevel 3, one per line, byte for byte;
   - `<name>.out`, the STC-S text written back from the object read with StcsArea, StcsCoords and StcsProps all set, at StcsLength 70 and Indent 0, line for line including the trailing space `AddItem` leaves, with `<name>.out-20` and, for a row marked `indent`, `<name>.out-indent` (stage 2);
   - `<name>.write-warnings`, for a document whose writes give warnings, those warnings, one per line, which each write must give; without the file each write must give none, which the port and the C checker both check;
   - `<name>.error`, for a document the reader rejects, in place of the three reading files: the C name of the error code on its first line and the message on its second;
   - `<name>.moc`, for a row with `moc=<order>`, the MOC the CDS `moc` crate's `stcs2moc` builds from the document's text at that order, in its ASCII serialization and nothing else, so Aladin and MOCPy read it, with `<name>.fullin.moc`, the cells the CDS crates find fully inside the document's region at that order, in the same form.
   The dumps are `.native` rather than `.ast` because `every_transformable_fixture_has_a_section` in `test_transform_oracle.rs` takes every `.ast` file under the fixture tree for a transform fixture that needs an oracle section; these are reading expectations, not transform fixtures.
   `tests/test_stcschan_corpus.rs` checks that the documents on disk and the rows of `corpus.txt` are the same set and that each document has exactly its expectation files, so a document with a missing expectation file fails rather than being skipped, and checks every file.
   The C library writes the other expectation files with `check_stcs_corpus --write`; the test's ignored `write_expectations`, run with `STCS_CORPUS_WRITE=1`, writes the `.moc` and `.fullin.moc` files from the CDS crates.
   For each `.moc` the test regenerates the MOC with the crate and requires the same text, so an upgrade of the crate that changes its rasterization is seen, and makes the full-in and overlap sets with `stcs_oracle.rs`'s `cds_bracket`, a visitor that calls the `cdshealpix` coverage functions as `stcs2moc` does and keeps each cell's full flag: the overlap set must be `stcs2moc`'s MOC, which pins the visitor to the crate, and the full-in set the `.fullin.moc` file.
   It builds the port's `Moc` at the same order from the Region the port reads with StcsArea alone and checks that the Moc contains every cell of the full-in set and lies within the overlap set, both exactly, since a cell fully inside has its center inside and a cell whose center is inside overlaps the region.
   The port's `Moc` is made with MinOrder equal to MaxOrder, so that every cell at the order is tested at its center; with the default MinOrder the search starts at cells large enough to miss a Region smaller than a cell, or a corner that enters a cell between the points tested in it, and the comparison would test the search rather than the Region.
   That rule is what lets two correct rasterizers of one shape differ: only where a cell straddles the edge.
   A row has `moc=-` when the port rejects the document or the CDS crate refuses it, and the test checks that one of the two holds, so that every document both read is compared: the crate reads only the space sub-phrase, only in ICRS and degrees, refuses a simple Position and a Convex, and at version 0.19.3 refuses every Box, as its `visit_box` reads the first `BSIZE` value for both sizes and so never finds the semi-minor axis shorter than the semi-major one.
   A document whose cells AST and CDS make differently, so that the rule cannot hold, goes in `CDS_MOC_EXCLUDED` with the reason, with a companion test that fails when an excluded document starts agreeing.
   The Box was the expected case; as the crate refuses every Box no document with one is compared, and the PositionInterval documents, which AST reads as Boxes, would be held to the same bracket rule (full-in within AST within overlap, exactly).
   The documents in the list are those whose Region covers the whole sky, of which the C library makes an empty Moc (`docs/issues/c-library-quirks.md`).
   The `stc-s` crate must parse a document exactly when its row says `stcs=yes`; a document outside the IVOA grammar (one the reader rejects for a stray word, or one using the `TDT`, `ET`, `IAT` and `TEB` time scales AST accepts beyond it) has `stcs=no`, with the grammar point named in the row's comment.
   The corpus starts with the six `teststcschan.c` documents, `test3`'s nine, `stcs-ex1.txt`, and the compound region of Figure 1 of Berry and Draper's 2010 ADASS paper (ASP Conference Series 434, 213), the example that started this work:

   ```text
   Union ICRS GEOCENTER (
      Circle 180 10 20
      Circle 190 10 20
      Intersection (
         Circle 120 -10 20
         Difference (
            Circle 130 -10 20
            Circle 125 -10 2
         )
         Not (Circle 118 -8 3)
      )
      Box 165 -30 30 60
   )
   ```

   (AST warns that `GEOCENTER` becomes `TOPOCENTER`; the CDS crate reads `Difference` as a symmetric difference, as AST does; the CDS crate refuses the `Box`, so this document has `moc=-`, and the same compound without the Box is a second document that is compared.)
   It grows with documents the builder writes to reach every shape, every sub-phrase, every time scale and reference position word, `fillfactor` and `unit`, `Not`, nested compounds, and each warning and error path the C reader and writer have.
   One of them, `time-identifier`, starts its time sub-phrase with `Time`, which crashes the C library at the pin (`stcschan.c:3715` has `timeid = TIME_ID;` inside a comment); its three expectation files were written by the port and checked byte for byte against the C library built with that line moved out of the comment, and the one-line fix goes upstream with the corpus (stage 3), before which `check_stcs_corpus.c` cannot pass on it.
   The same files go to C with a C test program, `ast_tester/check_stcs_corpus.c`, that reads each document and compares the text written back, compares the `.native` dumps as text, and compares the warnings and the error, run under ctest; the corpus is finished only when that program passes against the C at the pin (item 5).
   There is no probe and no generated `cases.rs`: the corpus's expectations are authored by the port and validated by the CDS crates and by C, instead of captured from C.
3. The Digits=300 write from `testcorruptinput.c`'s `test_documents` joins `test_corruptinput.rs`, whose module docs are updated.
4. The Channel dump oracle gains StcsChan (above).
5. Fixtures: the corpus under `fixtures/stcs/`, `stcs-ex1.txt` and the demos' sample files under `fixtures/programs/stcschan-demos/` are written here first, then go to C in one upstream change with `check_stcs_corpus.c`, after which the pin moves and the tree is re-mirrored.
   The `fixture-mirror` job is red on a branch whose fixture tree is ahead of the pin, so no stage's branch merges before the pin has caught up with its fixtures; `DIST_MANIFEST` follows the existing rules.
6. No exclusion list is expected between the port and the corpus.
   If one is needed, it is named `STCSCHAN_EXCLUDED`, carries a reason per case, has a companion test that fails when a case starts passing, and is counted in `PLAN.md` §6 and `test_verification_ledger.rs`; `CDS_MOC_EXCLUDED` (item 2) is counted there too.
7. `cargo fmt`, the conda environment's `cargo-clippy --workspace --all-targets -- -D warnings`, and `RUSTDOCFLAGS="-D warnings" cargo doc --all-features` pass; `test_source_headers`, `test_area_membership`, `test_c_docs_audit` and `test_guide` pass.

### Documentation

- Module docs for `stcschan.rs` describe the class as C's class description does, including the list of what is not supported, with `# See also` naming `astStcsChan`.
  C citations stay in `//` comments.
- The guide: the section "Reading and writing STC-S descriptions (StcsChans)" (`sun_master.tex` line 15424) is ported into `guide/channels.md` with a doctest reading `stcs-ex1.txt`'s text from a string and writing a Region back; the README row changes from "dropped" to the anchor.
- `docs/audits/c-docs/ledger.tsv`: the six rows become ported with their Rust items.
- `CHANGELOG.md`: an `Added` entry under `Unreleased` for `starlink-ast`.
- `PLAN.md`: §5's row for the two fixes closes; §6's KeyMap-or-Node row records the StcsChan decision and stays open for XmlChan and YamlChan; §1 gets the attribute-strings row for MocChan and StcsChan; the tracker rows for `teststcschan.c` and the `stcschan-demo*.c` programs; the test-migration count.

## Stages

0. **Sync** (`u/timj/sync-c-37f52a20`, done 2026-12-02): the pin moved from `51123135` to `37f52a20` under the upstream sync protocol, recorded in `PLAN.md` §8.
1. **Read** (`u/timj/stcschan-1-read`): the type, attributes, `default_indent`, `Serializable`, `AnyObject` variant, the tokenizer, `ReadProps`, `Read`, and the result rules; `test1`'s and `test3`'s reading checks; the corpus directory with its first documents, their `.native`, `.props.native`, `.warnings`, `.error` and `.moc` files, the corpus test's reading checks and the CDS validation.
2. **Write** (`u/timj/stcschan-2-write`): `Write` and its helpers with the two fixes; `test1`'s writing checks, `test2`, `test3`'s writing checks, the corpus's `.out` files and their checks, the Digits=300 check, the dump oracle cases.
3. **Demos, the C side and documentation** (`u/timj/stcschan-3-demos`): the five examples and their tests; `check_stcs_corpus.c` and the fixtures upstream, run against C there, then the pin move and mirror; the guide section, ledger, CHANGELOG and PLAN.

Each stage ends with the gates of "Tests and gates" item 7 green and the corpus test green with no `STCSCHAN_EXCLUDED` entry.

## Decided by the user

- Four sequenced projects in this order: StcsChan, the browser STC-S and MOC page, XmlChan NATIVE and QUOTED, the STC-X reader.
- No third-party STC-S parser: `stcschan.c` is ported directly.
- The properties KeyMap is public API and stays a KeyMap, keys as C's.
- `Channel::read` returns C's polymorphic result as an `AnyObject`; no typed read struct for now.
- The `stcschan-demo*.c` programs are ported.
- The three C defects are fixed upstream rather than mirrored (Starlink/ast PR 122), and the port follows master at `37f52a20`.
- The corpus is constructed here, validated with the CDS Rust crates (`stc-s` and `moc`), then copied to C, where a C test must pass on it; this reverses the usual upstream-first order for these fixtures.
- Figure 1 of Berry and Draper's 2010 ADASS paper is a corpus document.

## Calls made by Claude, not yet reviewed by the user

- `ChannelConfig::default_indent`, following `default_skip` and `default_full`, rather than an `indent` override on `StcsChan` alone.
- The demos as cargo examples plus a `demos` test module that repeats each core, rather than binaries or doctests.
- Demo 3 writes SVG through `SvgGrf`; its PGPLOT device argument becomes an output file path.
- The demos' sample files live upstream under `ast_tester/fixtures/programs/stcschan-demos/` so the mirror rule applies; `stcs-ex1.txt` at the C repository's root stays where it is.
- Attribute strings for the four attributes are a non-goal here, kept with MocChan's in a `PLAN.md` §1 row.
- The test file sits in the `regions` area program, where `test_mocchan.rs` is.
- The corpus layout: one directory, `fixtures/stcs/`, with the document and its expectation files under one name, rather than a manifest with inline expectations; a missing expectation file fails the test.
- The CDS comparison rule: the port's Moc at one order contains the CDS full-in set and lies within the CDS overlap set, both exactly, with `CDS_MOC_EXCLUDED` for documents whose Moc falls outside those bounds; order 8 unless a document's size asks for another, recorded in the document's `corpus.txt` row so that the `.moc` and `.fullin.moc` files are pure MOC text.
  The rule replaced an earlier one that let the two MOCs disagree anywhere in the CDS MOC's one-cell boundary ring.
- The port's `Moc` in that comparison is made with MinOrder equal to MaxOrder, so the comparison tests the Region and not the search's default starting order.
- Even the bracket cannot see a wrong cell between the full-in and the overlap sets, which is exactly where the port's center rule and the CDS overlap rule differ, and the CDS crate refuses every Box, so the Box documents are not compared with it at all.
  Every `stcs=yes` document whose area the port makes a Moc of is therefore also compared cell for cell with a center-rule oracle, `tests/common/stcs_oracle.rs`, which evaluates the document's shapes, as the STC-S reader builds them, with plain spherical geometry at the center of every HEALPix cell of the order; the AllSky documents and the PointList are excluded by name in `CENTER_RULE_EXCLUDED`, as C makes their Moc empty.
- The `.moc` and `.fullin.moc` files are committed and regenerated by the test, so a change in the CDS crates' rasterization is a test failure and not silent drift.
- The reading expectations are `.native` files holding the read with all three attributes set, rather than `.ast` files holding the Region alone, so that the coordinates are checked and the transform oracle's coverage test does not take them for transform fixtures.
- No C probe and no `cases.rs` for StcsChan: the corpus expectations are authored here and checked by C upstream.
- The C test program is a new `check_stcs_corpus.c` rather than more documents in `teststcschan.c`, so that it can walk the fixture directory.
- Three stages with the branch names above.
- A write does not change the caller's objects.
  C's `Write` holds the `PROPS` KeyMap (or the KeyMap that is itself the properties) by shared pointer and `WriteRegion` writes `ID`, `REFPOS`, `UNIT`, `TIMESCALE`, `FRAME`, `FLAVOUR`, `ERROR`, `DERROR` and the fill factor into the caller's nested KeyMaps as it goes, and `GetRegionProps` negates the caller's Region in place and back; a second `astWrite` of the same KeyMap in C sees the first write's additions.
  `Channel::write` takes `&AnyObject`, so the port works on copies.
  This is an aliasing artifact of C's reference counting, and the rule for those (`docs/issues/c-library-quirks.md`) is to record them there, not reproduce them: the entry says that C's write mutates its input and the port's does not, and no oracle case dumps a KeyMap after writing it or writes the same KeyMap twice expecting C's second output.

## Left to the builder

- The order in which the C helpers are ported within each stage, and the names and signatures of the private items.
- Whether the module is one file or split as suggested.
- The exact set of corpus documents beyond those named, as long as every warning and error path in `stcschan.c`'s reader and writer is reached by at least one and every shape has a `.moc` or a `CDS_MOC_EXCLUDED` reason.
- The expectation file formats' details (the `.error` lines, the `corpus.txt` fields), kept the same on both sides.
- Which `.head` fixtures the demos' tests use.
- The wording of the module docs and the guide section, within the documentation rules of CLAUDE.md.

## Later projects

Recorded here so they are not lost; each gets its own design when its turn comes.

### The browser STC-S and MOC page (project 2)

- A separate page under `web/`, built by the same tooling and sharing `crates/ast-plotter-wasm` and its worker with the FITS plotter.
- Inputs: an STC-S description, an optional second description, an optional MOC in any text serialization `MocChan` reads, a list of points in the first description's frame, Plot attribute settings, width and height.
- Outputs: a grid with the first region outlined and filled, the second and the MOC drawn alongside, the points as markers; the overlap verdicts between each pair; each point's inclusion verdict; the STC-S as AST writes it back; the Native text; the warnings.
- An option to show the first region as a MOC at a chosen order, drawn cell by cell as Aladin draws a MOC.
  The path exists: the spatial Region picked out of the read result, `Moc::set_max_order` and `Moc::add_region`, then `MocChan` for the text and the Moc as a Region for drawing and masking.
  Cell outlines need each cell's corners in sky coordinates, which the Moc's private HPX machinery (`make_corners`) computes for its boundary; exposing cell corners is the one new library piece.
  That piece exists: `Moc::cell_boundary`, added by the egui demo (2026-12-03-stcs-moc-demo-design.md).
- Fill through `mask_data` on the plot box, painted on a canvas under the SVG by the page, which handles holes and negation; the outline through `draw_region_outline`.
- Projection with no header: chosen from the spatial region's bounds (TAN for a small region, ZEA for up to a hemisphere, AIT for AllSky or wider); time, spectral and redshift axes reported as text bounds.
- The paper of 2010 (Berry and Draper, ASP Conference Series 434, 213) shows the target rendering: the compound STC-S text beside a filled region with holes over an RA and Dec grid.

### XmlChan NATIVE and QUOTED (project 3)

- `xml.c`'s SAX-and-DOM reader stops after the first usable element and reads one object per call from a stream that may hold several top-level elements and trailing text.
  `roxmltree` needs one complete document and does not fit; `quick-xml` (MIT, pure Rust, no required dependencies, already in `Cargo.lock` through the demo's winit) is a pull parser over `BufRead` and does.
  A small owned element tree built from its events replaces the C DOM for the element being read.
- The writer is hand-rolled; `astXmlShow` and `astXmlFormat` formatting and `OutputText`'s XmlLength splitting are about 300 lines.
- The NATIVE and QUOTED formats map one to one onto the existing `Node` tree (`_attribute` with `name`, `value`, `desc`, `default` and `quoted`; `_isa`; a nested element with `label` and `desc`), so this half is a second renderer and parser of `Node`.
- The user accepts XML output that is semantically equal to C's rather than byte-equal, if that saves work; the plan is to aim for C's bytes where they cost nothing and gate on canonicalized XML plus a separate line-length check, so the gate never fails on whitespace.
- Error-message parity on corrupt XML may need per-case hardening exclusions, since the parser's messages are not C's.

### The STC-X reader (project 4)

- XmlChan's IVOA format: about 35 `*Reader` functions, some 60% of `xmlchan.c`, building `Stc*` Regions, SkyFrames, TimeFrames and SpecFrames from STC-X elements; pure domain logic, unaffected by the parser choice, ported whole.
- The `Stc` classes exist (`regions/stc.rs`), taking `Vec<KeyMap>` AstroCoords.
- `teststc.c` and its ten `teststc_eg*` documents (already mirrored) are the gate; `testcorruptinput.c`'s STC document checks join the hardening tests.

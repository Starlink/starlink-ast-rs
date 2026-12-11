# XmlChan design: the STC-X (IVOA) reader

Status: approved by the user 2026-12-10, after the builder check, the two decisions it led to (the coverage bar and C fixes, under "Approaches") and the user's own addition that a 1.30 document is refused with a clear message ("The schema version").

Revision, 2026-12-10, after the implementation: the build corrected the design and its plan in these places, and the text below is otherwise left as approved.
`XML_IVOA_EXCLUDED` was not empty at first: `teststc-eg7` and `teststc-eg8` were listed, because C's `CircleReader` transforms the Circle's center and radius in place through a MathMap whose evaluation overwrote its input, so their captured dumps differed from the port's on 12 PointSet value lines; the MathMap fix merged as Starlink/ast PR 133, the dumps were regenerated, and the rows re-entered when the pin moved to `25a8d20c` on 2026-12-11, leaving the list empty as designed.
`teststc.c` holds 252 `stopit` checks and 9 `checkdump` calls, each with three failure sites in its helper, not 259 checks.
The ten IVOA element names map to seven readers, C sending four Stc names to `StcMetadataReader`; the 39 readers are 29 named by a corpus document's text (`IVOA_READERS_GATED`), 28 of them reached by a read, and 10 not (`IVOA_READERS_UNGATED`); `CoordScalarIntervalReader` is named only inside an ignored `PixelSpace`, and is held by `a_coord_scalar_interval_from_eg5`.
`astStcSetObs` is a protected function, absent from the public header the C documentation ledger covers, so it has no `#[doc(alias)]` or ledger row; `StcBuilder::obs` is its public form and carries the correspondence in a `//` comment.
`ObservatoryLocationReader` was ported with `ObsDataLocationReader`, its only caller, rather than with the coordinate readers.
A reader's failure is `XmlChan::fail`, which returns the `AST__BADIN` error for the caller to return, in place of a `report` at failure severity followed by an unreachable branch.
C's `Report` tests Strict before it adds a warning, so with Strict set a warning condition is the error at any ReportLevel.
Some unit tests were renamed for what the documents hold: `m81_geo_d_space_frame_ignores_its_height`, `m81_time_iso_to_mjd` (`teststc-eg1.xml`'s Time has no TimeInstant), `eg10_box_center_and_size`, `a_polygon_from_the_row_that_holds_one` and `an_all_sky_from_the_row_that_holds_one`.

This is the second XmlChan project the first design named ("The next project: the STC-X reader" in `2026-12-09-xmlchan-design.md`).
That design's decisions on the parser, the writer, the corpus gate and the nesting bound stand and are not reopened here.

## Background

`XmlChan` reads and writes the NATIVE and QUOTED formats (PR 41, merged 2026-12-10) through the `Node` tree the native `Channel` renders.
Its third format, IVOA, is the read-only STC-X support of C's `xmlchan.c`: a restricted subset of the V1.20 draft of the IVOA Space-Time-Coordinates XML schema, which the guide calls "mainly of historical interest".
C reads an STC-X document into one of four `Stc` Regions (`StcResourceProfile`, `StcSearchLocation`, `StcCatalogEntryLocation`, `StcObsDataLocation`), each wrapping a Region in a Frame built from the document's `AstroCoordSystem` and carrying the document's `AstroCoords` as KeyMaps.
C never writes STC-X.

What the port already has:

- The four Stc classes as one generic `Stc<K>` with four marker kinds, `StcBuilder` with `coords`, and an `obs` PointList for `StcObsDataLocation` (`regions/stc.rs`).
- Every Frame, Region and Mapping class the readers construct (SkyFrame, TimeFrame, SpecFrame, CmpFrame, Interval, Box, Circle, Ellipse, Polygon, Prism, CmpRegion, NullRegion, PointList), `unit_mapper`, `convert`, `simplify`, `map_region`, `pick_axes` and the KeyMap API.
- `Strict`, `ReportLevel` and `warnings()` on every Channel, and `add_warning` on StcsChan alone (`channel/stcschan/mod.rs:427`).
- The element tree (`channel/xmlchan/tree.rs`: `XmlElement` with `name`, `prefix`, `namespace`, `declarations`, `attrs`, `items`), and the seam: `is_usable` sets the format default to IVOA for an element in an IVOA namespace and refuses it, and `make_object` returns AST__INTER for an element read in the IVOA format (`channel/xmlchan/mod.rs:586-625`).
- The upstream corpus checker `ast_tester/check_xml_corpus.c` and its mirror `tests/test_xmlchan_corpus.rs`, with three row kinds (`object`, `rejected`, `wrapped`) and a `format=ivoa` field that no row of kind `object` can use.
- The ten teststc documents, mirrored at `tests/fixtures/programs/teststc/teststc_eg1` to `teststc_eg10` (no extension), referenced by name only in `ast_tester/teststc.c` and `teststc.f`, and distributed, since `DIST_MANIFEST` ships `programs/` whole.
- Two more V1.20 documents in jniast's tests (`../starjava/jniast/src/testcases/uk/ac/starlink/ast/ChandraSTCResource.xml` and `M81KPNO.xml`, read by its `StcTest.java`). `ChandraSTCResource.xml` is `teststc_eg1` but for one element written `crd:Timescale` where eg1 has `crd:TimeScale`; `M81KPNO.xml` (an `ObsDataLocation` with pixel coordinates) matches none of the ten.

What C has (`src/xmlchan.c` at pin bd21b6d2, line numbers at that pin):

- `FindIVOAClass` (:4250) decides an element is IVOA when its namespace URI contains `STC`, `stc`, `IVOA` or `ivoa`, and maps nine top-level element names to readers: `STCResourceProfile`, `SearchLocation`, `CatalogEntryLocation` and `ObservationLocation` to `StcMetadataReader`, `ObsDataLocation` to `ObsDataLocationReader`, `AstroCoordSystem` to `AstroCoordSystemReader`, and `TimeFrame`, `SpaceFrame`, `SpectralFrame` and `RedshiftFrame` to their Frame readers.
  The schema version in the URI is never examined.
- `IsUsable` (:5217): an IVOA element is usable when `FindIVOAClass` gives it a reader; whenever the element is IVOA, the Channel's format default becomes IVOA.
- `MakeAstFromXml` (:5319) in the IVOA format calls the reader, then deletes every item of the element, because the IVOA readers do not remove the content they use and the leftover report would otherwise fire.
- 39 `*Reader` functions, about 7,600 lines with prologues, reached from the top-level readers through the document's content: `AllSky`, `AstroCoordArea`, `AstroCoords`, `AstronTime`, `Box`, `Circle`, `Constraint`, `Convex`, `Coord2VecInterval`, `Coord3VecInterval`, `CoordScalarInterval`, `Ellipse`, `Error2PA`, `Intersection`, `Negation`, `ObservatoryLocation`, `Polygon`, `PosAngle`, `Position2D`, `PositionInterval`, `Redshift`, `RedshiftInterval`, `Region`, `Spectral`, `SpectralInterval`, `Sphere`, `StcRegion`, `Time`, `TimeInterval`, `TimeScale`, `Union`, `Vertex`, plus the nine above.
- Helpers the readers share: `Report` (:9017), `ScanIVOAElement` (:9077, the required and optional sub-elements of an element, into an `IVOAScan`) and `FreeIVOAScan` (:4648), `FindElement` (:4156), `FindAttribute` (:4045), `FindNextIsA` (:4375), `FindObject` (:4456), `FindString` (:4565), `ElemValueD` (:3663), `ElemListD` (:3525), `AttrValueD` (:2249), `AttrValueI` (:2329), `AttrValueB` (:2407), `FillAndLims` (:3984), `MakeMJD` (:5444), `MakePos2D` (:5516, a `Position2D` element made from a `Position3D` by dropping its last axis), `ReCentreAnc` (:7870), `RedshiftSys` (:8701), `SpecSys` (:9701), `Ustrcmp` and `Ustrncmp` (:11892, :11977).
- `Report` has three severities, and the readers call it 48 times with `FAILURE` and 49 with `WARNING`; `RESET`, which would clear the warnings, is never called, as `channel.c`'s `Read` (:5961) clears them before every read. `WARNING` with Strict unset adds the warning `astRead(<class>): Warning whilst reading <article> <element> element: <msg>` at level 1. `WARNING` with Strict set, and `FAILURE` always, raise AST__BADIN `astRead(<class>): Failed to read <tag> element: <msg>`, where `<tag>` is the element's opening tag as `astXmlGetTag` formats it, not its name.
- Tests: `ast_tester/teststc.c` (ctest `teststc_c`, 259 checks over Examples 1 to 5, 1b and `misc`, reading the ten documents, simplifying, dumping and reading back, negating, checking classes, attributes, bounds and overlaps, and Example 1b checking Strict=1 gives AST__BADIN and Strict=0 gives five warnings, the first `astRead(XmlChan): Warning whilst reading a Position2D element: contains more than one <Size> element. AST can only use the first`); `ast_tester/testcorruptinput.c` (:1359-1500) reading an STC document and refusing three variants with a 300-character spectral unit, time scale and time (AST__BADIN).
- The guide: one subsection, `sun_master.tex:15402-15423`, "Reading IVOA Space-Time-Coordinates XML (STC-X) Descriptions", dropped from the port's guide (`guide/README.md:226`).

### The schema version

Every teststc document declares `xmlns="http://www.ivoa.net/xml/STC/stc-v1.20.xsd"`; five also declare `http://www.ivoa.net/xml/STC/STCcoords/v1.20` and `http://www.ivoa.net/xml/STC/STCregion/v1.20` on the prefixes `crd` and `reg`.
The adopted standard, STC-X 1.33 (IVOA Recommendation, 2007), uses the schema whose `targetNamespace` is `http://www.ivoa.net/xml/STC/stc-v1.30.xsd`.
So the version is in every document by definition, in the namespace URI, and C ignores it: a 1.30 document is read by the V1.20 readers and fails or warns wherever the two schemas differ.

## Intent

Complete XmlChan: the port reads every STC-X document C reads, to the same Object, the same warnings and the same errors, so that `teststc.c`, the STC-X cases of `testcorruptinput.c` and guide section 15402 can be ported and the XmlChan class has no dropped behavior.
The format is historical, but it is part of the C library's behavior that `pyast`, the Starlink suite and DS9 link against, and the port's rule is that the port reads what C reads.

## Goals

- Every one of C's 39 readers and its helpers ported at C's granularity, one Rust function per C function, with C's control flow.
- A gate shared with C: a new row kind in the XML corpus that reads an STC-X document and pins the native dump of the Object and the Channel's warnings, checked by `check_xml_corpus.c` against C and by `test_xmlchan_corpus.rs` against the port, both from one fixture tree.
- Every existing STC-X test document a corpus row: the ten of teststc, the two of jniast and the one of testcorruptinput, with their Strict and refusal variants.
- The readers no existing document reaches are ported from C all the same, named as ungated in the design and in `PLAN.md` with the document that would expose each, and kept honest by a test.
- `teststc.c` ported as `test_stc.rs` with all its checks; the STC-X cases of `testcorruptinput.c` added to `test_corruptinput.rs`; guide section 15402 ported; PLAN.md, CHANGELOG.md and the quirks document updated.
- Strict and ReportLevel behave as in C for every `Report` call, and `warnings()` holds C's texts in C's order.

## Non-goals

- Writing STC-X. C cannot, and the guide says so.
- Reading STC-X 1.30 or 1.33. There is no C oracle for it. The design leaves the hook (below) and records a 1.30 reader as a possible later project with its own design and its own oracle question.
- Exposing XmlChan through `starlink-ast-capi`. XmlChan is not in the C-ABI shim yet in any format; that is a separate change for the shim.
- Validating documents against the schema. C does not; it reads what it understands and reports what it does not.

## Anti-goals

- A tolerance, threshold or fallback with no analogue in `xmlchan.c`. Where C fails, the port fails with C's message; where C warns, the port warns with C's text.
- A reader that accepts content C reports on, or reports on content C accepts.
- A corpus grown with hand-written documents to chase coverage of a format the guide calls historical. The user's decision: read what the existing test documents hold, and leave full coverage to a future request for the adopted standard.
- An ungated reader that looks gated. Each one is named, with what would expose it, and a test fails when a corpus document starts reaching it without the list changing.
- A gate that can pass without comparing: every row must have its files, an excluded row must have a reason and a companion test, and no comparator may normalize what the corpus does not exercise.
- Porting the readers before the corpus exists upstream. The fixture tree is one tree, added upstream first.

## Constraints

- The repository rules in `CLAUDE.md` and `docs/porting-hazards.md`: C-first, extension points at C's granularity, no heuristics without a C analogue, fixtures mirrored from upstream, `DIST_MANIFEST` and the cutdown tier, exact-bytes corpora with the libm allowance off Linux (`common::corpus_text_eq`), the commit and prose conventions.
- The corpus checker's contract: a row's kind decides where its files are and what is checked, `--write` captures expectations and removes the files the name would have as another kind, the `.native` inputs and the documents are never written, and `fixtures/xml/README.md` is the one description of the layout.
- The CI `fixture-mirror` job diffs the two fixture trees, so the upstream PR lands first and the port PR copies its tree byte for byte at the pin it moves to.
- The upstream work goes on a branch of the submodule that the user pushes and merges (`u/timj/xml-ivoa-corpus`); nothing in `../ast` is touched, and the branch is fetched and rebased before any commit.
- The port PR starts from `main` after the upstream merge, on `u/timj/xmlchan-stcx`, and moves the pin with the full sync protocol (PLAN.md §8, the audit pin lines, probe freshness, the guide README line, the quirks document).
- No `Mutex`, `Arc` or allocation in any Frame setter; the readers are a read path and touch no hot path.

## Approaches

### The gate

1. **Port teststc and the hardening cases only.** Rust assertions on a handful of attributes per document, as C's test checks them. No upstream work. A reader that sets a wrong Epoch, unit or axis label passes if teststc never asks.
2. **A new corpus row kind upstream first, then port against it, with teststc as a second gate.** Pins every field every reader sets, byte for byte against C, and gives C a regression test it does not have. Costs an upstream PR and a wait for its merge. **Chosen by the user**, as for the NATIVE and QUOTED formats.
3. **A Rust-only oracle probe under `tools/oracle_fixtures`** capturing C's dumps into `cases.rs` files. Rejected: it holds only the port to the text, and the probe captures would be floating-point `cases.rs` files, which this repository only recaptures on macOS.

### The reader architecture

1. **One Rust function per C reader, same control flow, dispatch by element name in `find_ivoa_class`.** C's readers are a flat static table called by name, not vtab extension points, so there is no per-class seam to preserve and nothing to invent. **Chosen** (my call, from the C-first rule).
2. **A trait per element kind with a type per STC-X element.** Rejected: an architecture C does not have, which would diverge from C's control flow exactly where `Report` fires.
3. **A schema-driven declarative reader.** Rejected on the same grounds, and because C's reader is not a schema validator.

### The schema version

1. **C's acceptance only**: any namespace with `STC` or `IVOA` in it is read by the V1.20 readers, and the version is never derived. Faithful, but a later 1.30 reader would have to be threaded through the dispatch from scratch.
2. **Derive the version from the namespace URI in `find_ivoa_class` and pass it to the reader table**, with `V1_20` the only variant and C's loose match mapping onto it. Behavior is C's; the dispatch records what it saw.
3. **As 2, and refuse a document whose namespace is the adopted standard's with one clear error**, instead of reading it with the V1.20 readers until some element differs and a message about that element appears. **Chosen by the user**: the version is in the document by definition, so the port says what is wrong where it can first know it. This is a deliberate divergence from C, recorded in the XmlChan documentation and PLAN.md, not a quirk of C.
4. **Read 1.30 and 1.33 too.** Out of scope: no oracle.

### The coverage bar

The builder check asked how much of the reader code the corpus must reach before the port starts, since C has 48 `Report` failure sites and 49 warning sites behind its 39 readers.

1. **Every reader reached by an accepted document.** About ten hand-written V1.20 documents for the readers the existing documents never reach (`Constraint` and `Convex`, `Coord3VecInterval`, `Ellipse`, `Intersection`, `Negation`, `Union`, `Sphere`, `PosAngle` and `Error2PA`, and the `AstronTime` forms other than `ISOTime` and `JDTime`; the corpus rows, once captured, showed that `AllSky`, `Box`, `Polygon`, `Vertex`, `Redshift` and `Spectral` are reached after all).
2. **Every reader and every `Report` site reached.** Fifty to seventy rows, most of them refused documents, and a permanent check that the set reached equals the set declared.
3. **The existing test documents only**: teststc's ten, jniast's two and testcorruptinput's one, with their Strict and refusal variants; the readers they never reach are ported from C with no row and listed. **Chosen by the user**: V1.20 is a format the port must read but the guide calls historical, so the C library's fixture tree is not grown by dozens of documents for coverage's sake; full coverage waits for a request to read the adopted standard, whose documents would reach those readers anyway.

### C fixes in Phase A

The builder check asked whether Phase A may fix the C library when a reader can be reached only through a C crash or defect, as PR 130 shipped the `OutputText` fix with its corpus.
With the existing documents as the bar the question narrows: C is fixed in the upstream branch only if one of those documents fails to read because of a C defect, and the fix is recorded in `docs/issues/c-library-quirks.md` as resolved upstream.
A crash met while preparing a variant goes in the quirks document and the variant is left out.

### What an IVOA row pins

1. **The native dump of the Object and a `.warnings` text file, one warning per line.** **Chosen** (my call).
2. **The dump of the warnings KeyMap** instead of a text file. Rejected: the `Warning_<n>` keys and the KeyMap's dump boilerplate add nothing the line order does not already say.
3. **The dump alone.** Rejected: `Report`'s WARNING branch is half its behavior, and Example 1b's five warnings are the one place C's own tests pin a warning text.

## The design

### Phase A: the upstream corpus (Starlink/ast)

Branch `u/timj/xml-ivoa-corpus` in `reference/starlink-ast`, from upstream `master` at or after bd21b6d2.

**`check_xml_corpus.c`** gains a fourth kind, `ivoa`, and a field `strict=0|1` (default 0) that `ivoa` and `rejected` rows may give.
An `ivoa` row reads `xml/ivoa/<name>.xml` once through an XmlChan with the row's Skip, Strict and, when given, XmlFormat (the default lets the namespace decide, as it does in use).
The read must give one Object.
Its dump through a default Channel must be `xml/ivoa/<name>.native`, compared by the rule of `compare_dumps.c` as the other kinds are.
The texts of `astWarnings` on that XmlChan, in `Warning_1`, `Warning_2`, ... order, one per line and each followed by a newline, must be `xml/ivoa/<name>.warnings`, compared exactly; a row with no warnings has an empty `.warnings` file, so that every row has its files and no absence is ambiguous.
The read after must give no Object and no error, as the wrapped kind already checks.
With `--write`, the `.native` and `.warnings` of an `ivoa` row are captured from the library and the files the name would have as another kind are removed; the `.xml` document is never written.
A `rejected` row with `strict=1` reads with Strict set, so a document whose only fault is a warning pins the AST__BADIN message C makes of it.

**`fixtures/xml/README.md`** describes the kind, the field, the `xml/ivoa/` directory and the two expectation files, in the style of the existing kinds.
**`CMakeLists.txt`** resolves the input of an `ivoa` row to `xml/ivoa/<name>.xml` where it resolves the other kinds' inputs, so each row becomes an `xml_corpus_<name>` ctest and `regen_xml_corpus` captures it as now.

**The ten teststc documents** are renamed in place to `fixtures/programs/teststc/teststc_eg<N>.xml`, with `teststc.c` and `teststc.f` following; the port's mirror follows at the pin move.

**Rows.** Names are my proposal; the builder keeps them short and lower-case with hyphens, as the corpus does.

- `ivoa/teststc-eg1.xml` to `teststc-eg10.xml`: copies of the ten documents. `teststc-eg1.warnings` holds Example 1b's five warnings.
- `ivoa/jniast-chandra.xml` and `ivoa/jniast-m81kpno.xml`: jniast's two documents, with a README note of where they come from (starjava, LGPL). The first pins how C reads an element whose name differs from the schema's in case alone.
- `ivoa/corruptinput-stc.xml`: the document `testcorruptinput.c:1360-1380` reads successfully.
- `rejected/teststc-eg1-strict.xml` with `strict=1`: AST__BADIN from the first `WARNING` site the document reaches, its message `Failed to read <tag> element: <msg>` with the opening tag of that `Position2D` element.
- `rejected/stc-long-unit.xml`, `stc-long-timescale.xml`, `stc-long-time.xml`: the three refused documents of `testcorruptinput.c:1453-1500`, AST__BADIN.

No document is written to reach a reader these do not reach.
The README lists, from the element names in the documents, which readers the rows reach and which they do not.

The existing rows `ivoa-skip0`, `native-as-ivoa` and `ivoa-sibling-skip1` keep their expectations: a NATIVE document read as IVOA is still AST__INTER with the same message, since `FindIVOAClass` still has no reader for `Frame`.

The C ctests at the branch head must pass in full before the user pushes it.

### Phase B: the port

Branch `u/timj/xmlchan-stcx` from `main` after Phase A merges.
The first commit moves the pin to the merge commit with the sync protocol, mirrors the fixture tree and the teststc rename, and extends `test_xmlchan_corpus.rs` with the `ivoa` kind and the `strict` field so that the new rows fail until the readers exist.
The existing rows must still pass at that commit.

**Module layout.** `crates/starlink-ast/src/channel/xmlchan/ivoa/`, one function per C function, named in snake_case after it (`stc_metadata_reader`, `astro_coord_area_reader`, `elem_value_d`, ...), each with a `// C: xmlchan.c:<range>` provenance comment.
A split by subject is the builder's: the Frame readers, the Region readers, the AstroCoords and value readers, the two Stc readers, and `mod.rs` with the dispatch, `report` and the shared helpers.

**Dispatch.** `find_ivoa_class(elem) -> IvoaClass` where `IvoaClass` says whether the element is IVOA, the `StcxVersion` its namespace names, and the reader for its name if there is one.
`StcxVersion` has two variants. `V1_20` is named by a URI containing `stc-v1.20`, `STCcoords/v1.20` or `STCregion/v1.20`, and by any other URI with C's four substrings, as C's acceptance, with a comment saying so. `V1_30` is named by a URI containing `stc-v1.30`, the `targetNamespace` of the adopted standard's schema (`http://www.ivoa.net/xml/STC/stc-v1.30.xsd`, STC-X 1.33).
`is_usable`'s IVOA branch becomes C's: usable when there is a reader, and the format default becomes IVOA whenever the element is IVOA; a `V1_30` element with a known name is usable, so that it is read and refused rather than passed over at Skip 1.
`make_object`'s IVOA branch refuses a `V1_30` element with AST__BADIN, one message naming the namespace and saying XmlChan reads the V1.20 draft of STC-X only, before any reader runs; otherwise it calls the reader and then treats the element as consumed, which is what C's deletion of every item achieves. The AST__INTER text stays for a name with no reader.
The version is the one the usable element's own namespace names; the namespaces of its children are not examined, as C does not examine them.

**Report.** `report(elem, severity, msg)` on XmlChan ports `Report` with C's `WARNING` and `FAILURE` severities and C's two message formats, the class name `XmlChan`; `RESET` has no caller in C and is not ported, the warnings being cleared at the start of every read as `channel.c` clears them, which XmlChan's read already does (`channel/xmlchan/mod.rs:664`).
The `<tag>` of the failure message is the element's opening tag formatted as `astXmlGetTag` formats it, which `tree.rs`'s `tag_text` already produces for the leftover report.
`add_warning` moves from StcsChan to `ChannelBase`, taking the class name as StcsChan's does today, so both channels share C's `AddWarning`; StcsChan's call sites keep their texts.

**The element tree.** The readers need read-only queries that `tree.rs` does not have yet: the child elements of a name, an attribute's value, the character data of an element, the n-th item and its kind.
They are added to `XmlElement` as methods mirroring `astXmlGetAttributeValue`, `astXmlGetNitem`, `astXmlGetItem`, `astXmlCheckType` and `astXmlGetValue`.
The readers never mutate the tree; the one place C builds an element while reading is `MakePos2D`, which makes a new `Position2D` element from a `Position3D` for `AstroCoordsReader` to read, and the port builds that element the same way.
`ScanIVOAElement` ports as a function returning the scan as an owned value, so `FreeIVOAScan` has no counterpart.

**The readers' AST calls.** Every facility the readers call exists in the port; the builder maps each C call onto its Rust name as the C-docs ledger already does for the public ones.
`StcBuilder` gains the `obs` setter that `astStcSetObs` is, since the builder holds the field but no method sets it.
`Stc`'s coords are the KeyMaps `AstroCoordsReader` builds, with the keys `regions/stc.rs` already defines.

**Numbers and times.** `ElemValueD`, `ElemListD`, `AttrValueD` and `MakeMJD` port C's parsing and conversion calls one for one; a 300-character unit, time scale or time must fail as `testcorruptinput.c` expects, through the same path.

**Tests.**

- `test_xmlchan_corpus.rs`: `Kind::Ivoa`, the `strict` field, `every_ivoa_document_reads_to_its_dump_and_warnings` comparing the dump with `common::corpus_text_eq` and the warnings exactly, and the read after giving nothing; `every_row_has_its_files_and_every_file_its_row` extended to `xml/ivoa/` and the two files; an exclusion list `XML_IVOA_EXCLUDED`, empty, with its companion test.
- The ungated readers: a list `IVOA_READERS_UNGATED` of (reader, the STC-X element that reaches it, the document that would expose it), and a test that scans every corpus document for element names and fails when an ungated reader's element appears in one, or when a reader not on the list has no document that names its element. The element name stands for the reader because each STC-X element name reaches one reader through `RegionReader`, `AstroCoordAreaReader` and `AstroCoordsReader`; the test is a text-level proxy, named as such in its doc comment, and it is what keeps the list honest without instrumenting the readers.
- `test_stc.rs`: the port of `teststc.c`, all 258 checks across its seven parts, reading `tests/fixtures/programs/teststc/teststc_eg<N>.xml`; no cutdown `ignore`, since `DIST_MANIFEST` ships `programs/` whole; added to the area program the builder judges right and to `PLAN.md`'s tracker.
- `test_corruptinput.rs`: the STC document read, and the three long-text refusals, under the names the file already uses for its document cases.
- `test_xmlchan.rs`: unit tests for `find_ivoa_class` (the version derivation for both variants, the loose match, a name with no reader) and `report` (both severities with Strict on and off, ReportLevel 0); and the 1.30 refusal, an inline document that is `teststc_eg4` with the `stc-v1.30.xsd` namespace, read to AST__BADIN with the one message, at Skip 0 and Skip 1. No corpus row pins this, since C reads that document with its V1.20 readers and the port's refusal is the port's own.
- The hardening oracle and the fuzz regressions are unchanged unless the readers surface a C crash, which then follows the quirks procedure.

**Documentation.**

- Guide: section 15402 ported into `guide/channels.md` after the XmlChan section, in the port's words, and the README row changed from "dropped" to its anchor; the guide gates then pass with no dropped row for XmlChan.
- `XmlChan` and `XmlFormat` rustdoc: IVOA is read, what it produces, the Strict and ReportLevel behavior, and the version note, including that a 1.30 document is refused where C would read it with the V1.20 readers.
- `PLAN.md`: the tracker row for `teststc.c` to ported, the STC-X cases of `testcorruptinput.c`, a §6 row for the IVOA corpus (count and relaxations), the §8 record of the pin move, and the 1.30 refusal listed with the port's other deliberate divergences from C.
- `CHANGELOG.md`: an Added entry under Unreleased.
- `docs/issues/c-library-quirks.md`: any C behavior the readers mirror that upstream should hear of; the existing "NATIVE document read as IVOA" entry stays as it is.

### Left to the builder

- The exact Rust signatures of the readers and helpers, translating C's out-parameters to return values.
- The module split within `ivoa/`.
- The exact text of the Strict and refusal variants derived from the existing documents.
- Whether `strict=` is parsed for `object` and `wrapped` rows too (harmless) or refused as `n=` is for non-wrapped rows.
- The test area that holds `test_stc.rs`.

### Risks

- A variant may hit a C defect. The rule above keeps crashes out of the corpus and in the quirks document, and fixes C only for a document the port is promised to read.
- The readers convert units and times, so a captured `.native` could carry a last-bit platform difference. The corpus is captured on Linux x86_64, where the text must match exactly; elsewhere `corpus_text_eq` allows libm rounding on numeric tokens only, as the StcsChan corpus already does.
- `teststc.c` has 259 checks and the jniast documents are new coverage; both may expose Stc or Region behavior the port has not met. Those are port defects to fix in this PR, as the loader bugs the XML sweeps exposed were in PR 41.
- About a third of the readers ship with no row. They are ported line for line from C and reviewed against it, and `IVOA_READERS_UNGATED` says so; a later corpus of adopted-standard documents is where they get their gate.

## A later project, not this one

An STC-X 1.30 reader would start from `StcxVersion::V1_30`, which today selects the refusal, a second reader table, and a corpus of 1.33 documents whose expectations have no C oracle; its design would have to settle where the expectations come from before anything is built.
That corpus is also where the V1.20 readers left ungated here would get their rows, since the two schemas share most element names.

# YamlChan design: the class and reading ASDF

Status: approved by the user 2026-12-11, after the builder check.
Revision, 2026-12-11: the pin moved to `f0b825e2` (the sync on `u/timj/sync-c-f0b825e2`) before the readers were written; line citations follow it.
Revision, 2026-12-11: the pin moved to `804806f0` on `u/timj/yaml-corpus`, whose `44e03396` makes `ReadStep` report an error for a null transform on a step that is not the last, which crashed C; `yamlchan.c` line citations follow it.
Revision, 2026-12-12: the pin moved to `36790646` on `u/timj/yaml-corpus`, whose six commits from `497b4692` to `ad35a285` make the compound readers and others report an error for invalid documents that crashed C, and define two reads that depended on memory C never set; `yamlchan.c` line citations follow it.
Revision, 2026-12-12: the pin moved to `8a8f7e80` on `u/timj/yaml-corpus`, whose `e6c2ca6a` makes `ReadSkyProjection` (and `ReadFrame`) stop once the class test has reported an unsupported version, which crashed C for a `fitswcs_imaging` projection; `yamlchan.c` line citations follow it.
Revision, 2026-12-12: the pin moved to `4202290b`, whose `832521a7` makes `astMapPutElem<X>` in `keymap.c` remove the element it added for a value it cannot convert, which crashed C for a mapping key given first as a string and then as a mapping; `yamlchan.c` is unchanged.
Revision, 2026-12-12: the pin moved to `e8281a16`, whose `77f751b4` makes `ReadSequence` copy the rows of an array in the order of their indices, where it copied them in the string order of their keys and read an array of more than ten rows out of order; the port's `read_sequence_inner` follows it, and `yamlchan.c` line citations follow the pin.
Revision, 2026-12-12: the pin moved to `a88e7cae`, whose `6888bf3b` makes `ReadDivide` report a divide whose first transform has no outputs, which crashed C for a divide of two identity transforms of no dimensions; `yamlchan.c` line citations follow it.

Revision, 2026-12-12, after the implementation of project 1: the build corrected the design in these places, and the text below is otherwise left as approved.
Every reader `ReadTransform` dispatches to is ported.
`divide` and `fitswcs_imaging`, whose C readers keep the transform's description in the stand-in Mapping's associated KeyMap, were the last, read once every Object carried C's associated KeyMap; the corpus test lists no row as waiting for a reader.
C stores a `divide`'s two operands in that KeyMap by reference, shared with the CmpMap that applies them; the port stores copies, and counts them towards `MAX_YAML_MAPPINGS` and `MAX_YAML_MAPPING_NESTING` (each two levels below the Mapping that holds them, as a Native dump nests them), so divides nested in one another, which double the Mappings at each level, are refused at the fifth level rather than growing exponentially.
"The in-memory tree" settles KeyMap or Node for the reader only.
The port has three limits that C does not have, all `AST__YAML` refusals: `constants::MAX_YAML_NESTING` (131) on the nesting of the YAML, `constants::MAX_YAML_MAPPING_NESTING` and `constants::MAX_YAML_MAPPINGS` (129 each) on the Mappings a read builds, and `constants::MAX_YAML_COPIED_VALUES` (100000) on the values the anchors and aliases of a document copy.
The design had one nesting limit; the Mapping limits exist because a `compose` or `concatenate` of n transforms nests n CmpMaps and the recursive code that simplifies, copies, drops and dumps them overflowed the stack, and the copy bound because C copies an aliased entry as the port does, so aliases of aliases grow exponentially.
Every one is documented as the port's own in the YamlChan module docs and `PLAN.md` §6.
A read within every limit simplifies everything a `concatenate` holds at each enclosing level, as C's `ReadConcatenate` does, and `MAX_YAML_SIMPLIFIED_VALUES` bounds that work for one read.
Anchor names are recovered from the event span as described under "Anchors", and are checked, with an internal error where the text is not where the parser's account puts it.
A file that is not UTF-8 changes the existing `FileSource`, which the design did not touch: a line that is not UTF-8 is read with U+FFFD in place of each sequence that is not, where it had ended the text at that line.
A YamlChan reading such a file therefore gives an Object, or an `AST__LYAML` where the replacement breaks the YAML, where C refuses every such file with `AST__LYAML`; closing that needs the `Source` trait to tell its reader that bytes were replaced, a pending design decision in `PLAN.md` §6.
The "Parser errors" relaxation has two rows, `malformed-flow` and `bad-indent`, compared by code alone as `YAML_PARSER_MESSAGE_RELAXED`.
The undefined alias is not in that list: saphyr refuses `undefined-alias` itself, where libyaml passes it to C's reader, which gives `AST__BASDF`, so the row is `YAML_EXCLUDED` with a companion test that holds the port's code.
The corpus has 139 rows (92 object and 44 rejected compared exactly, 2 relaxed, 1 excluded), grown from the seven fixtures, and 186 reader-branch captures and 4 step-shape captures beside it.
Its comparator is stricter than the design's: on macOS aarch64, where the dumps were captured, the dumps are compared byte for byte, and elsewhere by `astEQUAL`'s rule, as the C checker compares them, not by the 4-ULP allowance of the Native comparator.
One reader-branch capture, `rotate3d-phi-zero`, differs from C in the last bit on that platform and is excluded there.
`YamlChan` is a variant of `starlink_ast::AnyObject` (in `serial/`), which is what makes it dump and load; `starlink-ast-capi` was not touched, having no per-class variants, and the shim's `astYamlChan` and the attribute-strings layer are not done.
The `Indent` setter is `YamlChan::set_indent`, which refuses 1 to 10 as C's `SetIndent` does; `config_mut().set_indent` stores any value, as C's loader does.
Of the reading tests of `testyamlchan.c`, 13 of 26 have counterparts, not the earth-location and constant-polynomial tests named in "Tests and gates": C's versions build a FrameSet or a Mapping and write it before they read, so they wait for project 2 (the earth location and constant polynomial readers themselves are held by corpus rows).
The tests of the three `corrupt_*.asdf` fixtures and of `zenithal_perspective.asdf`, which read only, are ported.
The guide section for YamlChan, which the design left to project 3, was written in this project, in `guide::channels`, since the class reads; it will need its writing and NATIVE halves added then.
The hardening is `test_yamlchan_mutation.rs`, which damages every corpus document and reader-branch capture 200 ways read from memory and 20 ways read from files and requires each damaged read to return, within a time budget, an Object or an error; `test_nesting_limits.rs` and the YamlChan part of `test_corruptinput.rs` add the limits and the repeated long key.
Writing and the NATIVE encoding fail with `AST__NOYAML`, whose message in `ast_err.msg` is "AST was configured without YAML support", so the port's own text, "Reading is not yet supported by this port." or "Writing is not yet supported by this port.", carries the meaning.
(Both are gone: project 2 removed the error for writing ASDF, and project 3 those for writing and reading the NATIVE encoding.)
The C library was changed on the submodule branch `u/timj/yaml-corpus` during the build, each change for a crash on an invalid document that the corpus or the port found, or for a valid document read wrongly, and the pin and the line citations moved with them: `44e03396` (a step with a null transform that is not the last), `497b4692` (a `compose` or `concatenate` whose forward list cannot be read), `150f74c0` (a `fix_inputs` key that is repeated or out of range), `f06d3ec1` (a polynomial with more coefficient rows than fit), `25dd6630` (an inverse PermMap folded past its `inperm` array), `00149d35` (window bounds tested only where set for a one-input polynomial), `ad35a285` (further crashes on invalid documents), `e6c2ca6a` (a sky projection of an unsupported version inside a `fitswcs_imaging`), `832521a7` (in `keymap.c`: a mapping key given first as a string and then as a mapping), `77f751b4` (the rows of an array of more than ten rows, read in the string order of their keys), `6888bf3b` (a `divide` of transforms with no outputs), and the corpus rows `804806f0`, `36790646`, `8a8f7e80`, `4202290b`, `e8281a16` and `a88e7cae`.

Revision, 2026-12-12: two more port-only limits bound the time and memory a small document can cost, both `AST__YAML` refusals counted from the document alone.
`constants::MAX_YAML_SIMPLIFIED_VALUES` (20000) bounds what one read gives its simplifications: the port simplifies where C does and nowhere else (`ReadAffine`, `ReadConcatenate`, the domain WinMap of the polynomial readers, `ReadFitswcsImaging` and `ReadWcs`'s restricted simplification), and each simplification is charged, before it is made, the values of the transform or step it is read from and the inputs and outputs of the Mappings in it that hold no other.
Before the limit, nested single-transform `concatenate`s aliased by many steps took 199 s for 28.5 KB, and the slowest documents found within the new limit take 0.6 s in a release build, where C takes 0.17 s.
`constants::MAX_YAML_FRAME_AXES` (10) bounds the axes a frame that lists no axis properties takes from its transform, as C's `ReadFrame` bounds a frame that lists them; a 6 KB document of `identity` steps of 65536 axes allocated 655 MB, and C 930 MB.
Both are in the YamlChan module docs and `PLAN.md` §6, with the measurements.
Revision, 2026-12-13: the pin moved to `734d68ef`, whose `90911314` makes `ReadFrame` take the number of axes of a frame that lists no axis property from its `naxes`, or two for a `frame2d`, before its transform, `b49dac6d` makes `ReadTransform` fold a PermMap with its custom inverse's own permutation and with the constants of both, and `734d68ef` makes the class tests match the whole of a class name; the reader follows each, and `MAX_YAML_FRAME_AXES`, which also bounds `naxes`, is half `MAX_YAML_SIMPLIFIED_VALUES`.
Revision, 2026-12-15: the pin moved to `a58d9e63`, on the branch that carries the write's fixes; the reader follows each change since `a5263afb` that touches it: `8cf7887c` reads a hexadecimal number with a fraction as a double, `b76a9990` reads a quoted `.nan` or `.inf` as a string, `c601f99a` reads the YAML spellings of NaN and the infinities and a number with an exponent or out of the range of an `int` as a double, `3e094d2f` reads a frame of any number of axes, `7683f234` reads the `healpix` and `healpix_polar` projections, `0bd2b965` reads the `barycentricmeanecliptic` reference frame, `95bf93f0` reads a `celestial_frame` whose latitude axis comes first, and `80092066` gives a YamlChan a copy constructor that does not share its buffers.
The scalar rule under "Background: how C reads" is the rule at that pin, and the `yamlchan.c` line citations of this document follow it.
Revision, 2026-12-16: project 3 ([`2026-12-16-yamlchan-native-design.md`](2026-12-16-yamlchan-native-design.md)) ported the NATIVE encoding, reading and writing, and removed the temporary divergences this document records for it: no read or write of a YamlChan fails with `AST__NOYAML`, and the `PLAN.md` rows are gone.
The guide's YamlChan section has its writing and NATIVE halves, and `testyamlchan.c` is fully ported.
The pin moved to `243068e3` on the reference branch, whose thirteen commits after `a58d9e63` are listed in the NATIVE design's revision notes, and then to `7e348462`, the upstream merge of that branch.

The first of three sequenced projects that port `YamlChan`, the last C class with no Rust counterpart.
This document fixes the decisions that hold for all three and designs the first in full.
Projects 2 and 3 get their own design documents when they start.
Related: the port design, [`2026-04-20-rust-port-design.md`](2026-04-20-rust-port-design.md) ("Channel / Plot split", "Serialisation"); the XmlChan design, [`2026-12-09-xmlchan-design.md`](2026-12-09-xmlchan-design.md), whose Channel-subclass template and corpus pattern this follows; the KeyMap design, [`2026-08-06-keymap-port-design.md`](2026-08-06-keymap-port-design.md) ("Deferred decisions"); `PLAN.md` §6 (KeyMap or Node; relaxations) and the `testyamlchan.c` tracker row.

## Intent

The user wants Firefly (Caltech-IPAC, GitHub issue 12) to read the WCS of Roman ASDF/GWCS files through the Rust library, in the browser.
The user also wants parity with the C library, so the whole class is ported, not only the part Firefly needs first.
Reading comes first because it is what Firefly needs; writing and the NATIVE encoding follow.
The port does what the C YamlChan does today, no more.
The ASDF and GWCS handling of the C library is supported by the Roman team, so the user does not want to change it as part of this work; whatever Roman files need beyond the C class is a later upgrade, made in C by its maintainers and then ported.
The measure of project 1 is therefore the C library's behavior on the ASDF it supports, starting with the fixtures of `testyamlchan.c`.

## The three projects

| | Project | Delivers |
|---|---|---|
| 1 | Reading ASDF (this document) | The `YamlChan` type, its three attributes, its own Native dump and load, the YAML reading layer, every ASDF reader of `yamlchan.c`, the reading corpus |
| 2 | Writing ASDF | Every ASDF writer, byte for byte against C built with libyaml |
| 3 | The NATIVE encoding | Reading and writing AST Objects as NATIVE YAML; `testyamlchan.c` fully ported; the guide section |

They are stacked pull requests on GitHub: each is reviewed and tracked on its own, and each builds on the one before.
Branches: `u/timj/yamlchan-read`, then `u/timj/yamlchan-write`, then `u/timj/yamlchan-native` (my naming; the user may rename).

## Goals of project 1

- `YamlChan`, a `Channel`, with the attributes YamlEncoding, VerboseRead and PreserveName, C's defaults, and C's rule for the YamlEncoding default, which follows the tags of the last document read (`ReadYAMLEvent`, `yamlchan.c:12273`; `YamlToAst`, `:20474`).
- Reading: `read` returns the FrameSet described by the first `gwcs/wcs` object of an ASDF document, built by ports of every reader `ReadTransform` (`:11733`) dispatches to and of `ReadWcs`, `ReadStep`, `ReadFrame`, `ReadBaseFrame`, `ReadCelestialFrame`, `ReadEarthLocation`, `ReadNDArray` and the quantity, time and unit helpers they use.
  This includes the ASDF changes of the `73965fec` sync that waited for the class (one-input and separable polynomials, the ndarray with no data entry), and whatever the pin holds when the work starts.
- YAML anchors and aliases resolve as C resolves them: an alias takes a copy of the entry its anchor named.
- C's errors, with C's codes and text, for every condition `yamlchan.c` itself detects (AST__YAML, AST__BYAML, AST__BASDF, AST__NOTMP and the rest).
- A YamlChan's own Native dump and load, byte for byte with C.
- The reading tests of `testyamlchan.c` that need no writer, ported.
- A reading corpus in the shared fixture tree with a C checker ("Tests and gates").
- The documentation that goes with a ported class, for what exists after this project: module and item docs with `#[doc(alias)]`, ledger rows, a `CHANGELOG.md` entry, the `PLAN.md` rows.

## Non-goals of project 1

- Writing of any kind: project 2 (ASDF) and project 3 (NATIVE).
  Until then `write` on a YamlChan returns an `AstError` that says writing is not yet ported; it never panics and never writes partial text.
- Reading the NATIVE encoding: project 3.
  The `YamlEncoding::Native` value exists, is settable, dumps, loads and is detected as the default from a Starlink tag, but a read that selects it returns an `AstError` saying so.
  This is a temporary divergence of the port, recorded in `PLAN.md`, that project 3 removes.
  (Removed by project 3, 2026-12-16.)
- ASDF features the C class does not have: the `spectral_frame`, `temporal_frame` and `composite_frame` classes, JSON `$ref` references, binary blocks as ndarray sources, and transforms outside C's list (`yamlchan.c:20596-20606`).
  The port fails on them as C fails.
- Anything Roman files need that the C class lacks, decided by the user on 2026-12-11.
  In particular C looks for the `gwcs/wcs` object only among the entries of the top-level mapping (`YamlToAst`, `:20981`), and the port does the same; a WCS nested deeper is not found by either.
  No change is made to the ASDF handling of the C library in this project.
- A new public `Source` over bytes.
  The existing sources are used; a caller with a whole ASDF file in memory passes its YAML text.
  This is revisited with the Roman upgrade.
- Attribute strings (`starlink_ast::attributes`) for the three attributes, and the C-ABI shim's `astYamlChan`.
  YamlChan joins MocChan, StcsChan and XmlChan in the `PLAN.md` §1 row.
- The guide section for YamlChan: written in project 3, when the class is whole.

## Anti-goals

- Stopping halfway.
  Each project leaves the class usable for what it covers and says plainly what is missing; none of the three is optional.
- A second reading of ASDF.
  The readers are ports of C's readers, checked against C's output; they are not written from the ASDF schemas.
- A tolerance, threshold or iteration count with no analogue in `yamlchan.c` (CLAUDE.md, stop signal 1).
- A skip mode in the corpus tests, or a comparator that normalizes.
- A panic on user input.
  Firefly feeds this code files from the network.
- C code in `starlink-ast`, or a dependency that does not build for `wasm32-unknown-unknown`.

## Approaches considered

### The YAML library

Three ways were compared, with a throwaway program run over the seven ASDF fixtures against Homebrew's C libyaml 0.2.7.

| | `saphyr-parser` 0.4.1 | `libyaml-safer` 0.3.0 |
|---|---|---|
| Upkeep on 2026-12-11 | pushed that day; 74 contributors; six releases since late October; 135 dependent crates | last commit 2025-12-22; 4 contributors; 12 dependent crates |
| Open defects | an active tracker | two parser panics on malformed input, open since August 2024 |
| Standard | YAML 1.2; runs the YAML test suite | a line-by-line port of libyaml (YAML 1.1); its ignore lists skip 34 parser and 10 parser-error suite cases |
| The seven fixtures | the same event stream as the other, tags and directives included | the same |
| Aliases | by numeric anchor id, the name recoverable from the event's position; an undefined alias is the parser's own error | by name; an undefined alias is passed up |
| Parser error text | its own | C libyaml's, on the three malformed documents tried |
| Event emitter | none | byte-identical to C libyaml re-emitting all seven fixtures at indent 2 |
| wasm32, MSRV, license | builds; 1.85; MIT or Apache-2.0 | builds; 1.64; MIT |

1. **`libyaml-safer` for both directions.**
   C's bytes and C's parser messages by construction, but the reading side, which takes untrusted input, would rest on a dormant crate with unfixed panics.
2. **`saphyr-parser` for both, with our own emitter.**
   The maintained parser, but an emitter that imitates libyaml's layout rules is a second port.
3. **The hybrid: `saphyr-parser` to read, `libyaml-safer`'s emitter to write.**
   **Chosen by the user on 2026-12-11.**
   The maintained, standards-compliant parser faces the untrusted input; the libyaml port produces C's bytes from events the port itself generates, where the parser panics are not in play.
   The cost is that the parser's error text is saphyr's, which is relaxed as one named class ("Parser errors").
   If `libyaml-safer` has rotted when project 2 starts, the fallback is to port its emitter in-tree.

Project 1 adds `saphyr-parser` only.
`libyaml-safer` arrives with project 2.

### The in-memory tree

1. **A tree of `KeyMap`s, as C.**
   **Chosen by the user on 2026-12-11.**
   The ported KeyMap has `SortBy` and C's conversions between strings and numbers, which the readers lean on, so each reader stays checkable line for line against `yamlchan.c`.
2. A private ordered YAML tree: more idiomatic, but it re-derives KeyMap's conversion and ordering rules, where parity would drift.
3. `Node`: cannot express the ordering C uses as state, and ASDF is not a transliteration of the Native text.

This settles the `PLAN.md` §6 question for YamlChan: a KeyMap.

### Phasing

Three stacked projects, chosen by the user on 2026-12-11, over one project of about 20,000 lines of C.

## Background: how C reads

`yamlchan.c` is 22,179 lines at pin `a58d9e63`, on the corpus branch `u/timj/yaml-corpus`; `yaml_backend.h`, which hides libyaml or libfyaml behind one event interface, is 1,112.

`Read` (`:1661`) makes an empty anchors KeyMap, clears `gotwcs` and the default encoding, and calls `ReadValues` (`:12044`), which drives the parser through a five-state check: stream start, document start, the top-level mapping, document end, stream end.
Text reaches the parser through `AstYamlReader` (`:6952`), which takes one line at a time from the Channel's source, drops empty lines, and appends a newline to each.
With VerboseRead set, each line is echoed to standard output (`:7065`).

`ReadYAMLMapping` (`:12731`) makes a KeyMap with `SortBy=KeyAgeDown` and stores each key's value through `ReadYAMLEvent` (`:12490`):

- A mapping becomes a nested KeyMap holding its tag under the key `ASDFclass`, or a fixed anonymous marker when it has no tag.
  A tag containing the Starlink, astropy or STScI prefix sets the default encoding.
- A scalar that is not quoted and is a YAML spelling of NaN or an infinity (`.nan`, `.inf`, `-.inf` and their case variants) is stored as the bad value or an infinity (`ReadSpecialDouble`).
  Otherwise a scalar that `astChr2Double` reads as a finite number is stored as a double if it contains a `.`, an exponent (an `e` that is not in a hexadecimal number) or is out of the range of an `int`, and as an int if not; quotes do not change this.
  A scalar is stored as the bad value for the bad-value string, as a byte for `True` or `False` in any case, and otherwise as a string.
- A sequence is stored by `ReadYAMLSequence` (`:12836`) as a vector entry, through `PutIntoKeyMap`.
- An alias copies the anchored entry from the anchors KeyMap (`ReadYAMLAlias`, `:12365`); an anchor on any item copies the finished entry into it (`StoreAnchor`, `:13923`).

When a mapping tagged `gwcs/wcs-` ends, `gotwcs` is set, and every loop stops asking the parser for events.
The rest of the file, including any binary blocks after the document, is never read.

`YamlToAst` (`:20981`) then walks the top-level KeyMap for the first entry that `IsA` (`:5810`) says is a `wcs`, and `ReadWcs` (`:12182`) builds the FrameSet from its steps.
Class tests are generated by `MAKE_TEST` (`:6071-6264`): each compares the tag with a schema and class name and checks the version against the major and minor the reader supports, with AST__BASDF errors for a version it cannot handle.
`ReadTransform` (`:11733`) dispatches on the class to one reader per ASDF transform, names the result from the `name` property (as `Ident` with PreserveName set, else as `ID`), and wraps an explicit `inverse` into a TranMap, or folds two PermMaps or two PolyMaps into one.

No generic driver in another file calls back into YamlChan through its vtab, so there is no architecture seam to keep.
The dispatch inside the file, `ReadTransform` and the `IsA` family, is kept at C's granularity: one Rust function per C reader.

## Design

### Module layout

`crates/starlink-ast/src/channel/yamlchan/`, beside `stcschan/` and `xmlchan/`:

- `mod.rs`: the `YamlChan` type, `YamlEncoding`, the attributes, `Channel` and `Serializable` implementations, and the module doc.
- `events.rs`: the only file that names `saphyr-parser`.
  It feeds the parser from the `Source` and turns its events into the port's own event type, shaped like C's `AstYamlEvent` (type, anchor, tag, value).
- `tree.rs`: ports of `ReadValues`, `ReadYAMLMapping`, `ReadYAMLItem`, `ReadYAMLEvent`, `ReadYAMLSequence`, `ReadYAMLAlias`, `StoreAnchor` and `PutIntoKeyMap`, producing the KeyMap tree.
- `asdf/`: the ASDF readers, split by subject as the builder finds natural (class tests and getters; frames, time and earth location; ndarray and quantity; one group of transforms per file).
  Project 2 adds the writers beside them.

The module doc states how C's mutable-state conventions map onto owned values here (CLAUDE.md, H4): the anchors KeyMap, `gotwcs` and the default encoding are state of one read, held in a reader value that lives for the call, not fields of `YamlChan`; only the default encoding that outlives the read is kept on the Channel.
`PARENT_KM` belongs to NATIVE reading and is not needed until project 3, where it becomes a traversal stack as the KeyMap design anticipated.

### The YAML reading layer

- **Input.**
  The parser is fed lazily, one source line at a time, with empty lines dropped and a newline appended, as `AstYamlReader` does, so that the parser never sees text C's would not have been given.
  `saphyr-parser` takes a character iterator, which fits.
- **Stopping at the WCS.**
  The reader stops pulling events when the `gwcs/wcs-` mapping ends, as C does.
  This is what lets a file with binary blocks after its YAML be read, and it is a tested behavior, not an accident.
- **Tags.**
  The port's event carries the tag as the full resolved string, as libyaml reports it (`tag:stsci.edu:asdf/core/ndarray-1.0.0`); `saphyr-parser` gives a handle and a suffix, which `events.rs` joins.
  The throwaway comparison found the joined text equal to libyaml's on all seven fixtures.
- **Anchors.**
  `saphyr-parser` identifies an anchor by number, not name, and its scanner, which holds the name, is private.
  `events.rs` recovers the name as written from the source text: an anchored event's span starts at its anchor, or at a tag that the anchor follows after blanks, breaks and comments, and an alias's span starts at the alias.
  Event spans never start before the previous event's, so on each event the reader forgets the characters before its span; it keeps only the latest event's text and the parser's lookahead, about one line for the line-per-item YAML of a WCS.
  A position that does not hold an anchor or alias there is an internal error, never a guess.
  The anchors KeyMap is keyed by the name, and a redefined anchor replaces the earlier one; the copy and rename steps are C's, so a key that shares an anchor's name collides as it does in C.
  An alias to an anchor that was never defined is an error of the parser itself and joins the parser-error relaxation; one to an anchor that names no entry, such as an anchored empty sequence, gives C's message naming the anchor (`:12420`).
- **Parser errors.**
  A failure inside the parser is AST__LYAML, as in C, with C's prefix line and then the parser's own message and position.
  C's text here already depends on its backend: `testyamlchan.c` keeps one expectation for libyaml and another for libfyaml.
  C's prefix names its backend (`astRead(YamlChan): libyaml parse error:`, `:12101`), and the port's names its own parser in the same place, since a message that said libyaml would be false.
  The comparison is therefore of the error code alone, with the text relaxed as one named class in `PLAN.md` §6.
  The refusal corpus records C's text as written by a libyaml build, so the checker is built with libyaml, the backend the reference build already finds.
- **YAML 1.1 and 1.2.**
  ASDF declares `%YAML 1.1`; `saphyr-parser` is a YAML 1.2 parser that accepts the directive.
  The scalar typing is C's own rule, above the parser, so the 1.1 and 1.2 schemas do not enter.
  A document on which the two parsers produce different events is a finding to record in `docs/issues/c-library-quirks.md`, with a fixture, not something to paper over.

### The KeyMap tree and the readers

The tree is built exactly as C builds it: the same keys (`ASDFclass`, the anonymous marker), the same `SortBy` settings at the same places, the same vector-entry growth in `PutIntoKeyMap`, the same scalar typing.
Bookkeeping keys C adds and removes (`PREVIOUS_KEY`) are ported as C has them unless the builder can show from the C that a local variable is equivalent, in which case the module doc says so.

Each C reader is one Rust function of the same name in snake case, taking the KeyMap and returning `AstResult` of the Mapping or Frame.
Error codes and message text are C's.
The readers construct Mappings in C's shape, not merely C's arithmetic (CLAUDE.md, H2): a compose is the CmpMap C makes, an inverse is the TranMap C makes, and `SimplifyAsdf` and the unit handling are ported where the read path calls them.

The C getters (`Get0C`, `Get0A`, `Get0D` and their kin) are ported as a small set of helpers over `KeyMap`, since their rules for an absent key, a wrong class and a wrong type are where the AST__BYAML messages come from.

### Attributes and the Native dump

| Attribute | Type | Default | Notes |
|---|---|---|---|
| YamlEncoding | `Asdf` or `Native` | the default encoding of the last read, else C's fallback | set from text in any case; C's `Unknown` state is the unset state |
| VerboseRead | bool | C's | echoes each source line to standard output as it is read; on wasm it does what `println!` does there |
| PreserveName | bool | C's | an ASDF `name` becomes `Ident` when set, `ID` when not |

The exact defaults, the Channel attribute defaults the class overrides (`GetIndent`, `:1324`; `SetIndent` rejects some values, `:1904`), and the item names of the dump (`Dump`, `:21281`) are read from the C by the builder and checked by the dump test.
The Indent override is ported now, since it is part of the attribute surface and the dump, though only the writer uses it.

`YamlChan` is added to `enum AnyObject` in `starlink-ast-capi` so that it dumps and loads; the C-ABI constructor is not.

### Roman files

Not a gate of this project.
If the builder has a Roman WCS to hand, reading it with both libraries and recording what each says, in `docs/issues/`, is useful to the Roman team and to the later upgrade, but nothing in project 1 waits on it and no C change follows from it here.

## Tests and gates

1. **The reading corpus.**
   `crates/starlink-ast/tests/fixtures/yaml/`, mirrored from the C submodule as the `xml/` and `stcs/` corpora are.
   Each case is an ASDF document and the Native dump of the FrameSet C reads from it.
   A C program, `ast_tester/check_yaml_corpus.c`, regenerates and checks the dumps against the C library and must pass; it lives on a branch of the submodule (`u/timj/yaml-corpus`) that the user merges upstream.
   The branch adds test documents and the checker, and fixes to `yamlchan.c` for crashes the corpus and the port found on invalid documents (`44e03396`, and `497b4692` to `ad35a285`).
   A corpus document on which C misbehaves is recorded in `docs/issues/c-library-quirks.md` and reported, not fixed here.
   The corpus starts from the seven `testyamlchan` fixtures and grows to cover every reader, each supported projection family, every frame class, both forms of matrix and translation (ndarray and nested sequence), aliases, an explicit inverse of each foldable kind, both PreserveName settings, and a document with binary data after the YAML.
   The Rust test, `test_yamlchan_corpus.rs`, reads each document and compares its dump with C's by the existing Native comparator (exact text, with the 4-ULP allowance on numeric values and nothing else).
   No skip mode; a case that cannot match goes in a named exclusion list with a reason and a companion test that fails when it starts passing, counted in `PLAN.md` §6.
2. **The refusal corpus.**
   Documents C refuses, each with C's error code and message: an unsupported transform, a bad version in a tag, a missing property, a wrong type, an ndarray with the wrong shape, no WCS in the document, and malformed YAML.
   The port must give the same code and, where `yamlchan.c` issues the message, the same text; the parser-error class is compared by code only.
3. **`test_yamlchan.rs`.**
   The tests of `testyamlchan.c` that read only, by the public API: the YamlEncoding attribute, the ASDF header, the quantity, time and equinox, 1-D and 2-D transform, earth location and constant-polynomial readers, the ndarray with no data, the parser error, and the YamlChan dump.
   Its round-trip tests wait for project 2 and are listed in the file's header as waiting.
4. **Hardening.**
   A nesting limit on the YAML tree, as XmlChan and the Native reader have, tested in `test_nesting_limits.rs`, and the YamlChan parts of `test_corruptinput.rs` that the C `testcorruptinput.c` has (`test_documents`).
   A short fuzz or mutation run over the corpus that must produce errors, never panics; the builder chooses the tool.
   A panic found inside `saphyr-parser` is reported upstream with its input, and the builder stops and tells the user, who decides between waiting for a fixed release and a guard in `events.rs`; it is not caught with `catch_unwind`, which does nothing on wasm.
5. **Dump and load.**
   A YamlChan with each attribute set and unset dumps to C's bytes and loads back, through the existing channel dump oracle pattern.
6. **The standing gates.**
   `cargo fmt`, clippy with `-D warnings`, the docs gates, the source-header test, the area-membership test, the `package` job's distribution rule for fixtures, and a `wasm32-unknown-unknown` build with the new dependency.
   No transform path changes, so `ast-bench` is not in play.

## Left to the builder

- The split of `asdf/` into files, and the names of private helpers.
- The port's event type and whether `tree.rs` pulls events or is pushed them.
- The fuzz tool and its budget.
- The order of readers within the project, so long as the corpus grows with the readers.
- How `check_yaml_corpus.c` is built, following `check_xml_corpus.c`.

## Calls made in writing this, for the user to check

These were not decided in the conversation; each is my proposal.

- Until project 2, `write` returns an error and NATIVE reading returns an error, as recorded temporary divergences (removed by projects 2 and 3).
- The parser's error text is one relaxed class, compared by AST code alone, and the port's prefix names `saphyr` where C's names libyaml; the undefined-alias message joins it.
- A panic found in `saphyr-parser` stops the work for the user's decision.
- The pin may sit on the unmerged corpus branch of the submodule while the pull request is open.
- The corpus and its C checker live in the C submodule on a branch the user merges upstream, as for XmlChan.
- No byte-slice `Source` in this project; callers pass YAML text.
- Reading a Roman file is an optional finding, not a gate.
- The guide section waits for project 3.
- VerboseRead prints with `println!`.
- Branch names as given above.

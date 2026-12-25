# YamlChan fixes on the C reference branch

The port of the YamlChan ASDF writer was compared with the C library case by case (`crates/starlink-ast/tests/yamlchan_write_oracle/`), and every document C wrote for a FrameSet was read back by C; C's reader reads only a `wcs`, so a document written for a Frame or a Mapping alone cannot be read back.
Each defect that comparison found in C was fixed on the reference branch, in the 57 commits `ef9e3c8f..a58d9e63` of `reference/starlink-ast`, and the port follows each.
The port of the NATIVE encoding added the thirteen commits `a58d9e63..f5ba2a05`, listed under "NATIVE encoding fixes".
The seven commits after them, `f5ba2a05..243068e3`, answer the checks and the review of Starlink/ast pull request 134 and are listed under "Fixes from the pull request".
The pull request was merged upstream as `7e348462` on 2026-12-22, with one commit more, `fc28fc07`, which enlarges a buffer in `testyamlchan.c`.
This note lists them for the maintainer, grouped by what they change, one line each.
The entries of `docs/issues/c-library-quirks.md` named after a commit hold the details: the C location, what was observed and the test that holds it.
The defects still open, each with a question for the maintainer, are the YamlChan entries in the first section of that file; the ones that most need a decision are listed below.

## For the maintainer's decision

- **The marks in the Proxy slot.**
  The writer records which CmpMaps match no ASDF pattern in each Object's public Proxy slot (`c-library-quirks.md`, "YamlChan keeps its marks in the public Proxy slot of the Objects it writes").
  pyast keeps its Python object in that slot, so a YamlChan write from pyast followed by any call that returns the same Object to Python dereferences `0x1` or `0x3`; and a PermMap or PolyMap carrying any Proxy is written without its custom inverse.
  This predates the branch; a private record, such as a KeyMap of marked pointers held by the YamlChan, would remove it.
- **Documents whose root is a `transform` or `frame`.**
  The writer writes a Mapping or a Frame that is not a FrameSet under such a root, and the reader reads only a `wcs`, so neither reads back ("YamlChan does not read a document whose root is a `transform` or `frame`").
  Whether to read such roots, or to stop writing them, is deferred to a later ticket.
- **A PolyMap's iterative inverse of a bad target.**
  It gave minus infinity rather than the bad value; Starlink/ast pull request 136 makes it give the bad value ("RESOLVED (upstream e256cf92): A PolyMap's iterative inverse gives minus infinity for a bad target"), and the port follows.
- **`IsMapLinear` and an infinite output range.**
  It took an infinite range to have zero width, so a projection that reaches infinity could be found linear; Starlink/ast pull request 136 fixes it ("RESOLVED (upstream e8880df5): `IsMapLinear` takes an infinite output range to have zero width"), and the port follows.
- **gwcs compatibility.**
  The writer writes `naxes` alone for a frame that lists no axis property; gwcs reads `naxes` only with `axes_type`, so gwcs cannot build such a frame (`a58d9e63` says so in the comments).
  The documents carry no `#ASDF_STANDARD` line, without which gwcs 1.0.4 does not recognize the `step-1.0.0` and `frame-1.0.0` tags; Starlink/ast pull request 91's `cfd280a2` adds the line.
  Projection parameters are written in the hash order of a KeyMap ("YamlChan writes projection parameters in the hash order of a KeyMap"), which ASDF readers accept but makes the text depend on the hash.
- **Integer items written as doubles.**
  A PolyMap or ChebyMap writes the powers of its terms (`PF<n>`, `PI<n>`), and a GrismMap its interference order (`GrmM`), with `astWriteDouble`, and reads them with `astReadInt` ("PolyMap, ChebyMap and GrismMap write integer items as doubles").
  The NATIVE encoding writes them as `2.0`, which the Channel cannot read as an integer, so `1244193a` hands the Channel a plain scalar as its value rather than its text.
  Should these items be written with `astWriteInt`?
  Native dumps would not change, and a NATIVE plain scalar could then be read from its text.
- **An infinite double.**
  A Native Channel, and so a NATIVE YamlChan, writes an infinite double (`inf`, or `.inf` in YAML) that no Channel reads back ("A Channel writes an infinite double that no Channel reads back"); should it be read, or refused on writing?
- **A document whose root mapping is the tagged Object.**
  The root's tag is not looked at, so such a document detects no encoding and is reported as `AST__BADAT` "Unknown YAML formatting system -1" ("YamlChan reports a document whose root mapping is the tagged Object as an unknown formatting system").
- **An empty stream.**
  An empty source is an `AST__YAML` parse error, where a document with no Object is `AST__NOTMP` ("YamlChan refuses an empty YAML stream as a parse error").
- **The wording of `f1061cc8`'s message.**
  "The value of "zoom" is a YAML mapping or sequence that is not tagged as an AST Object." is new text, which the port copies.
- **Several Objects through one YamlChan.**
  Each write to a YamlChan is a YAML document of its own, and a read of a stream of two documents fails, as does each read after it, where a Native Channel reads both Objects from the equivalent text ("A YamlChan writes each Object as a document of its own, and reads no stream of two").
  Should a YamlChan read successive documents, one per read?

## Crash and sanitizer fixes

- `b431c141` Write an identity step between SkyFrames as an ASDF identity: writing such a step crashed.
- `9dfab813` Make a step whose Mapping cannot be written unwritable: a step between Frames that are not SkyFrames whose Mapping could not be written crashed the write.
- `e33f29e2` Initialise the component transforms of an ASDF compose or concatenate: a step that could not be written next to a SkyFrame annulled an uninitialized pointer.
- `9588edc3` Write an inverted PermMap with the permutation it uses: the writer read past a PermMap's arrays for a PermMap with constants, and wrote an inverted one with its stored permutation.
- `05c6b26e` Write a PermMap output that is bad for want of constants: the writer dereferenced a NULL array of constants.
- `f61c467a` Do not write a divide whose inverse cannot be written: writing such a divide crashed.
- `d1d070fb` Do not write a MatrixMap that has no matrix in the direction used: the writer wrote uninitialized memory as the matrix of an inverted singular MatrixMap.
- `1341fe18` Write a Frame of more than ten axes without overrunning an array.
- `459ccd91` Do not write the components of a CmpMap after a pattern match fails: the writer annulled unset component pointers after an error.
- `507074af` Return NULL from `astMtrGet` for a matrix that does not exist (`matrixmap.c`), which `38140f2e` relies on; adds `testmtrget`.

## Fixes of documents that were wrong

- `7bce633c` Give a YamlChan's sink whole lines only: lines were broken wherever libyaml flushed its 16 KB output buffer.
- `c601f99a` Write and read numbers as YAML spells them: `.nan`, `.inf` and `-.inf`, and an exponent after a decimal point, where C wrote `<bad>`, `nan`, `inf` and `1e+20.0`, which it could not read.
- `e199c00f` Write an inverted ZoomMap with the factor it applies, not its stored factor.
- `4b58fac5` Name an inverted angle-conversion ZoomMap from its Zoom attribute: after `e199c00f` an inverted ZoomMap within the tolerance of `AST__DR2D` could lose its name, the two tolerances differing (no news fragment, the change it corrects being unreleased).
- `a70e9e06` Write a PermMap with constant outputs as astropy writes the same model: a PermMap mixing constants with inputs was written with too many inputs.
- `34475bc7` Write the mapping of a `remap_axes` with one output as a sequence, as the schema requires: C wrote `mapping: 1`, which astropy fails to read.
- `efc8ced3` Do not write a divide whose numerator or denominator cannot be written: the `divide` was written with no `forward`.
- `3e1b5c5c` Write the operands of a divide in the directions the divide uses them, not the directions their own Invert attributes give.
- `86c640e6` Do not write an inverted Mapping as a divide: it was written as the divide it inverts.
- `e6288bd7` Check the permutations of a divide's PermMaps before writing it: a chain whose PermMaps do not fork and interleave was written as a divide.
- `d8a3dc34` Merge a conversion from degrees to radians with the right factor: a step from a SkyFrame, and its custom inverse, were scaled by the wrong conversion.
- `8cb7dc41` Merge a conversion into the custom inverse of a `scale` or `affine`, as into its forward transform.
- `a51acc7c` Keep the name and inverse of a `compose` simplified to one transform.
- `ac2ba6c5` Use each Mapping's own direction in `astFrameChain` (`frameset.c`): every Mapping after the first on a FrameSet's path was written in the direction of the first.
- `faf09a6f` Write nothing, without an error, for a SkyFrame ASDF cannot describe, where C reported an invalid NULL Object.
- `c6568f2f` Write nothing, without an error, for a PolyMap with an empty output.
- `38140f2e` Do not write a matrix whose bad value stands for a lost inverse.
- `ed58908c` Match an `affine` or `rotate3d` only among Mappings in series, not among Mappings in parallel.
- `a5263afb` Check a CmpMap again for an ASDF transform once it is inverted: a mark left by one write changed a later write of the same CmpMap.
- `d7ab7ea1` Mark after a failed ASDF match only the CmpMaps whose Mappings it searched, for the direction it searched them in: a component marked for the wrong direction, or never searched, was written differently as built, read from a Native dump, or after another write.
- `543e5e81` Keep the custom inverse of a conversion between radians and degrees, or of an identity, in an ASDF step: such a step was cancelled, merged or removed, and its inverse lost.
- `4cddbd61` Write each Frame axis's own default Symbol, Unit and Label: every axis with none set was given the default of the last such axis.
- `b8663202` Write a vector of one element, and the steps of a FrameSet of one Frame, as a sequence, as the schemas require.
- `90911314` Write the number of axes of a frame that lists no axis property as `naxes`, and read it: a FrameSet of one Frame read back with no axes.
- `2e257883` Write a WcsMap's axes in its own order: a WcsMap whose longitude axis is not its first was written with its axes in another order.
- `f74e35c9` Search the Mappings in an ASDF CmpMap that has an Ident: such a CmpMap was not expanded, so its components were marked as searched without being searched, and a later write could find a pattern the first missed.
- `55315278` Write a Mapping held twice by an ASDF CmpMap in each direction: a Mapping used forward in one place and inverted in another was written in one direction at both.
- `227c7ef9` Leave an unset Invert attribute unset after an ASDF write: `astTestInvert` reported it set after the write.

## Reader fixes

- `8cf7887c` Read a hexadecimal number with a fraction as a floating point value, not an integer.
- `b76a9990` Read a quoted YAML spelling of NaN or infinity as a string, as YAML takes it.
- `80092066` Give a YamlChan a copy constructor: a copy shared its buffers with the original.
- `3e094d2f` Read an ASDF frame of any number of axes, where C read at most ten of a frame that lists its axis properties.
- `95bf93f0` Read a `celestial_frame` whose latitude axis comes first, which C read with an invalid permutation.
- `7683f234` Read the `healpix` and `healpix_polar` projections, which C refused although it can read them.
- `0bd2b965` Read the `barycentricmeanecliptic` reference frame, which C documented and refused.
- `b49dac6d` Fold a PermMap with its custom inverse's own permutation and with the constants of both: the folded PermMap's inverse did not undo its forward transformation, and its constants were lost.
- `734d68ef` Match the whole of an ASDF class name, not its start: a truncated class name such as `shif` was read as the class it starts.

## Test, corpus, documentation and build changes

- `2b02adc3` Leave the YAML corpus out of the default distribution (`DIST_MANIFEST`).
- `23bdd0a9` Describe the rows of the YAML corpus that read the spellings of numbers.
- `b39a7deb` Add a YAML corpus row of hexadecimal numbers.
- `b0c6ee06` Say that reading `1e+20` as a number is an extension of YAML 1.1.
- `f20cccc8` Describe all that `SimplifyAsdf` does, in its prologue.
- `ce4a698a` Test a conversion that cannot be merged into a custom inverse that is a `compose`, in `test_write_merged_scaling`.
- `3701da26` Annul a concatenate's first transform only if it has one: latent, as the writer makes no empty concatenate.
- `d819f35a` Correct two YamlChan news fragments: one said the reader holds at most ten axis properties, which `3e094d2f` removed, and one said the Native dump changed, where only `astTestInvert` did.
- `90f49376` Mark the unused input YamlChan in `Copy`, which gave an unused-parameter warning under `-Wextra`.
- `a58d9e63` Say what gwcs does with an ASDF frame's `naxes`, in the comments and the fragment of `90911314`.

## NATIVE encoding fixes

The C round-trip test, added in the first commit below, reads each of the 1072 Native fixtures, writes it through an XmlChan and a YamlChan in their NATIVE encodings, reads it back, and compares the Native dumps; XmlChan passed every fixture, and the three YamlChan commits after it make YamlChan pass every one too.

- `1b2e691f` Round-trip the Native fixtures through XmlChan and YamlChan: adds `ast_tester/testchanroundtrip.c`.
- `9207be24` Keep the item after a NATIVE Object's second IsA: an item with a three-character name after it, such as a SpecFrame's `SoR`, was appended to the `IsA` and lost (19 fixtures).
- `1244193a` Read a NATIVE item from its quoted text or at full precision: a string that looks like a number, such as `2300.0`, read back as `2300`, and a double lost its last digits (six fixtures: the string and five doubles).
- `91e1655f` Write a NATIVE double with all its significant digits: `FmtDouble` dropped the last two as rounding error (50 fixtures); ASDF documents are written as before.
- `2fcc107d` Mark the end of a dump in testchanroundtrip's difference: the marker printed empty.
- `37b056e8` Keep the source text of a NATIVE item's first value only: `1244193a` kept the first quoted text, so an item given plain and then quoted was read from its second value (no news fragment, the change it corrects being unreleased).

The first four each add a news fragment, and the three fixes among them and `37b056e8` a check in `ast_tester/testyamlchan.c`.

The NATIVE oracle (`crates/starlink-ast/tests/yamlchan_native_oracle/`), which records what C writes for a representative set of Objects and what it reads from hand-written NATIVE documents, found two crashes and a defect the round-trip test does not reach, fixed in the three commits after them, each with a news fragment and a check in `ast_tester/testyamlchan.c`:

- `97075067` Do not crash loading a YamlChan dump with a long item name: with PreserveName or VerboseRead set and an item of the Channel class, the loader compared a NULL text.
- `f1061cc8` Refuse an untagged mapping as the value of a NATIVE item: a mapping with no AST tag where an item's value was expected crashed the read.
- `fb22aae3` Read a NATIVE 64-bit integer item from its text: an integer too large for an int was read as a double, so a KeyMap's int64 above 2^53 lost its last digits and one near the limits could not be read.

The final review of the port found another crash and a regression, fixed in the first two commits below, each with a news fragment and checks in `ast_tester/`, and two commits that change no result:

- `b224219e` Read an IsA or End item holding an Object as an Object item: an item named `IsA` or `End` whose value is an Object, in Native text or a NATIVE document, crashed `ReadClassData` (`channel.c`); a test in `testchannel.c` and `test_native_isa_end_object` in `testyamlchan.c`.
- `ebe5f3ce` Read a document with an item named SOURCE_TEXT: since `1244193a` a mapping with an item of its own named `SOURCE_TEXT` and a quoted scalar failed with `AST__MPGER`, in an ASDF document as well as a NATIVE one; `test_source_text_key` in `testyamlchan.c`.
- `26c2896f` Say that the PutIntoKeyMap fix also affects ASDF documents: rewrites the news fragment of `9207be24`.
- `f5ba2a05` Tidy the comments of the NATIVE YAML changes: a Starlink prologue for `testchanroundtrip.c` and rewrapped comments in `yamlchan.c`; no fragment, as nothing changes.

The port follows them all: its reading layer follows `9207be24`, keeps the text of quoted scalars as `1244193a` and `37b056e8` do and that of a large plain integer as `fb22aae3` does, its NATIVE writer writes every digit as `91e1655f` does, its NATIVE reader refuses an untagged item as `f1061cc8` does, its Native reader reads an `IsA` or `End` item holding an Object as `b224219e` does, and its reading layer keeps texts only in a `SOURCE_TEXT` entry holding a KeyMap as `ebe5f3ce` does.

Each fix that changes behavior is held by a check in `ast_tester/testyamlchan.c` or a row of the YAML corpus; the port's `test_yamlchan_write`, `test_yamlchan` and `test_yamlchan_corpus` follow them.

## Fixes from the pull request

The branch is Starlink/ast pull request 134, and was rebased there: the two fixups are squashed, `testyamlchan.c` passes with libfyaml and without gcc warnings, and `DIST_MANIFEST` distributes the three corpus documents that test reads, so the commits before these seven differ from those the port first followed in the test program and the manifest only.
The seven commits `f5ba2a05..243068e3`:

- `bb3ac386` Annul the transforms MergeAsdf takes from a concatenate: the two KeyMaps were leaked each time a conversion between degrees and radians was merged into a concatenate; no document changes.
- `e9432507` Store a TranMap's results in the PointSet its parent made: a TranMap given no output PointSet leaked one for each batch of points, as when it is the first Mapping of a series CmpMap; no result changes.
- `3b77396e` Name an affine, rotate3d or divide that is a whole CmpMap: the transform was written with no name, and now takes the CmpMap's ID, or its Ident if PreserveName is set; `test_write_whole_cmpmap_name` in `testyamlchan.c`.
- `00f67d1c` Report a missing Begin for a Begin item that holds an Object: an item named `Begin` whose value is an Object, where an Object is expected, crashed `Read` (`channel.c`); a test in `testchannel.c`.
- `fe0bef7f` Refuse an ASDF constant whose dimensions is not a number of inputs: a `dimensions` that is not from 1 to AST__MXAXES is refused with AST__BYAML before it sizes an array; `test_read_constant_dimensions` in `testyamlchan.c` and the corpus row `corrupt-constant-dimensions`.
- `469ea120` Give the number of documents the YAML corpus reads as ninety-nine: corrects the corpus's news fragment.
- `243068e3` Name the news fragments after pull request 134: renames the branch's fragments from `+<slug>.<type>` to `134.<type>.<n>`.

Each of the first five adds a news fragment.
Neither leak has a counterpart in the port, whose values are owned.
The port follows the other three: its ASDF writer names the transform of a whole CmpMap as `3b77396e` does, its Native reader reports the missing `Begin` as `00f67d1c` does, and its ASDF reader refuses the `dimensions` as `fe0bef7f` does; the write oracle's `affine-bare-id` and the read oracle's five cases of a constant's `dimensions` were recaptured at `243068e3`.

## News fragments

Read from `git -C reference/starlink-ast show --name-only` for each of the 57 commits `ef9e3c8f..a58d9e63` (`--stat` shortens the paths and hides fragments): 49 add or change a file under `newsfragments/` and 8 do not.
`b0c6ee06` changes the fragment `c601f99a` added (`+yaml-number-text.bugfix`), `d819f35a` corrects those of `1341fe18` and `227c7ef9`, and `a58d9e63` that of `90911314`.
The 8 without one:

- `4b58fac5`, the only change of behavior without a fragment: it corrects a change of `e199c00f` that is unreleased.
- `3701da26` and `90f49376`, which change no document and no result.
- Tests, corpus, documentation and build only: `2b02adc3`, `23bdd0a9`, `b39a7deb`, `f20cccc8` and `ce4a698a`.

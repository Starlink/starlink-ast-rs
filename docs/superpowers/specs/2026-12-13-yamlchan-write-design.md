# YamlChan design: writing ASDF

Project 2 of the three in [`2026-12-11-yamlchan-design.md`](2026-12-11-yamlchan-design.md), which this document sits under and does not repeat.
C citations are `reference/starlink-ast/src/yamlchan.c` at pin `734d68ef`.

## Intent

`YamlChan::write` writes a FrameSet, Frame or Mapping as ASDF, giving the bytes the C library gives when built with libyaml.
Matching C is the baseline.
Roman and gwcs support is improved afterwards, in step with C, starting from that baseline.

## Goals

- Every writer `Write` reaches for the ASDF encoding (:2320-2352): `WriteFrameSet`, `WriteFrame`, `WriteMapping`, every `WriteAsdf*`, `Write<Class>Map` and `WriteProxy*`, the CmpMap pattern matching (`IsAsdfTransform`, `FindAffine`, `FindRotate3d`, `FindDivide`) and `SimplifyAsdf` with `ExpandAsdf` and `MergeAsdf`.
- Output byte for byte what C writes, held by a capture of C's output for a set of Objects that reaches every writer and every branch a capture can reach.
- Every document the port writes reads back, through the port's reader, to what C reads back from the same bytes, but for the named exceptions of `WRITE_READ_BACK_EXCLUDED` (revision 1).
- An Object ASDF cannot hold writes nothing and returns `Ok(0)` with no error, as in C.
- The writing tests of `testyamlchan.c` that do not need the NATIVE encoding, ported.

## Non-goals

- The NATIVE encoding in either direction: project 3.
  The emission layer is written so that project 3 can use it, but nothing of `WriteBegin` to `WriteString` (:19469-20267), `StoreYaml0K` or `Use` is ported here.
- The libfyaml layout.
  C built with libfyaml writes different bytes; the port matches the libyaml build, as the reader's error corpus does.
- The `#ASDF_STANDARD` line of upstream pull request 91: it arrives when the pin moves past it, and every capture is then recaptured.
- Writing what C does not write (SpecFrame, TimeFrame, CmpFrame, Regions, the Mapping classes with no writer).

## Anti-goals

- Output that is valid ASDF but not C's bytes.
  A different key order, tag version, number format or line fold is a failure even when a reader accepts it.
- A writer derived from the ASDF schemas rather than from C's writer.
- A panic, or partial text left in the sink, for any Object.

## Approaches

The approach was settled in the parent design: `libyaml-safer`'s emitter writes the events, since it is a line-by-line port of libyaml and gave C's bytes for the seven fixtures tried.
It is still at 0.3.0, the version tried.
The fallback, if it cannot give C's bytes for some output C produces, is to port the emitter in-tree; it is taken only for a difference shown by a capture.

Two further choices are made here.

1. **The tree the writers build is a KeyMap, as in C.**
   `SimplifyAsdf` and `MergeAsdf` work on that tree by tag and by `name`, and rebuild parts of it; a typed tree would be a second design that has to give the same results.
   The KeyMap is `SortBy=AgeDown`, whose order after a key is put again the port's KeyMap already matches.
   Chosen.
2. **C's captured output lives in a port-only oracle, `tests/yamlchan_write_oracle/`, not in the C corpus.**
   The C corpus under `ast_tester/fixtures/yaml/` holds no writing expectations, and its form is under discussion upstream.
   A probe in `tools/oracle_fixtures/` writes each Object with the reference library, and a recapture script with a `--check` mode keeps the files honest, as `tests/yamlchan_read_oracle/` does.
   The alternative, adding `--write` expectations to the C corpus as the XML corpus has, can follow later by moving the files; it is not needed to hold the port to C.
   Chosen by me; the user may prefer the corpus.

## Design

### Module layout

- `channel/yamlchan/emit.rs`: the emission layer.
  A document writer over `libyaml-safer` with C's settings (line break LN, the Indent attribute, width and unicode left at libyaml's defaults; `%YAML 1.1`, one `%TAG`, explicit `---` and `...`), the `#ASDF 1.0.0` line written to the sink directly, C's splitting of the emitter's output into sink lines (`AstYamlWriter`, :6996), `FmtDouble` (:3699), and the walk of a KeyMap tree into events (`WriteValues`, `WriteYamlObject`, `WriteYamlEntry`, `StoreYaml*`).
- `channel/yamlchan/asdf/write/`: the writers, beside the readers.
  `tree.rs` (`StartAsdfKeyMap`, `StartAsdfTransform`, `Store*`, `StoreKeyMap`, `GetName`, the tag table with the versions C writes), `leaf.rs` (the `WriteAsdf*` functions), `mappings.rs` (`WriteMapping` and the per-class writers, `WriteProxy*`, `AddR2D`), `patterns.rs` (`IsAsdfTransform` and the three finders), `frames.rs` (`WriteFrame`, `WriteAsdfFrame`, `WriteAsdfCelestialFrame`, `WriteAsdfBaseFrame`, `WriteAsdfStep`, `WriteAsdfWcs`, `WriteFrameSet`), `simplify.rs` (`SimplifyAsdf`, `ExpandAsdf`, `MergeAsdf`).

### Owned values where C mutates

C's writer changes the Objects it is given: it sets Invert flags and restores them, sets the Proxy value `NOINV` on copies, and leaves `NOTASDF` on the caller's CmpMap, and on each CmpMap inside it whose Mappings the failed pattern match searched, after that match (`SetNotAsdf`, :13007).
The port's `write` takes the Object by shared reference and changes nothing in it.
A temporary Invert becomes a direction passed down or a copy; `NOINV` and `NOTASDF` become arguments or per-write state.
Whether C's lasting `NOTASDF` is visible to a caller (in a dump, or in a later write of the same Object) is settled by a probe in the first task; if it is, the difference is recorded in `docs/issues/c-library-quirks.md` and `PLAN.md` §6.
The module doc of `asdf/write/mod.rs` states the mapping before the first writer that depends on it.

### C's defects

- A crash or sanitizer error in C is fixed in C on the submodule branch, with a test, and the port follows the fixed behavior.
  The capture found five, fixed at pin `05c6b26e`: an identity step between SkyFrames is written as an `identity`; a step whose Mapping cannot be written makes the FrameSet unwritable, with no error; `WriteAsdfCompose` and `WriteAsdfConcatenate` start their components null; an inverted PermMap is written with the permutation it uses; and a PermMap output with a negative index and no constants is written as a constant of `AST__BAD`.
- Three other defects the capture confirmed were fixed in C at the user's request, at pin `e199c00f`: the sink is given whole lines, where C wrote the text at each flush of libyaml's 16 KB buffer as a line of its own and ended each document with an empty line; numbers are written as YAML 1.1 spells them (`.nan` for `AST__BAD` and NaN, `.inf` and `-.inf`, `1.0e+20`), where C appended `.0` to `<bad>`, `nan`, `inf` and exponent forms, and the reader reads those spellings; and an inverted ZoomMap is written with the factor it applies.
  The port writes and reads as the fixed C does, so the oracle's documents longer than 16 KB are compared byte for byte like any other.
- At pin `a70e9e06` C also writes a PermMap that mixes constant outputs with outputs fed by inputs as astropy writes the same model, a `remap_axes` followed by a `concatenate` of `identity` and one-input `constant` transforms, where it wrote a transform with several times the PermMap's inputs; writes the `mapping` of a `remap_axes` with one output as a sequence; and refuses, with no error, a PermMap with no inputs.
  `tools/oracle_fixtures/check_yamlchan_gwcs.py` checks the PermMap documents against astropy.
- At pin `86c640e6` C writes no `divide` whose numerator, denominator or custom inverse cannot be written, where it wrote a `divide` with no `forward` property or crashed; writes each operand of a `divide` in the direction the divide uses it, where it used the operand's own Invert attribute; and writes no inverted Mapping as a `divide`.
  Each such Mapping cannot be written, and the write gives nothing and no error.
- At pin `d1d070fb` C writes no MatrixMap in a direction for which it has no matrix, such as an inverted MatrixMap whose matrix is singular, alone or as the matrix of an `affine`, where it wrote uninitialized memory as the matrix.
  Such a Mapping cannot be written, and the write gives nothing and no error.
- At pin `1341fe18` C writes a basic Frame of more than ten axes with the symbol, unit and label of every axis, where it wrote past the end of an array of ten.
- At pin `459ccd91` a write that fails matching a CmpMap as one ASDF transform stops with that error, where C went on to annul component pointers it had not set.
- At pin `a5263afb` C writes a `wcs` that transforms points as the FrameSet does, but for the two defects fixed at `734d68ef`, after the fixes recorded as resolved in `docs/issues/c-library-quirks.md` (the scalings merged in the right direction and into a custom inverse, the name and inverse of a `compose` simplified to one transform, the direction of each Mapping on a path, the permutations of a `divide`, sequences matched only in series, a MatrixMap whose bad value stands for a lost inverse, a SkyFrame or PolyMap ASDF cannot describe giving 0, and a NOTASDF mark that records its direction); the reader reads frames of more than ten axes, a celestial frame whose latitude comes first, the HEALPix projections and `barycentricmeanecliptic`.
- Any other defect is mirrored and recorded in `docs/issues/c-library-quirks.md`, with a companion test that holds the mirrored bytes.
  The capture confirmed projection parameters in the hash order of a KeyMap.
- At pin `734d68ef` C marks after a failed pattern match only the CmpMaps whose Mappings it searched, for the direction it searched them in, so a document depends only on the Mapping written; keeps a conversion between radians and degrees, or an identity, that has a custom inverse; gives each axis of a Frame its own default Symbol and Label; writes a vector of one value, and the steps of a FrameSet of one Frame, as a sequence, and the number of axes of a frame that lists no axis property as `naxes`; writes a WcsMap whose longitude axis is not its first with its axes in its own order; and its reader takes `naxes`, folds a PermMap with its custom inverse's own permutation and constants, and matches the whole of a class name.
- The two defects found by reading the oracle back (revision 1), a FrameSet of one Frame with no axis properties that read back with no axes and a two-axis WcsMap whose latitude axis is first written as if its longitude axis were, are among those fixed at `734d68ef` (revision 2).
  C's reader reads only a `wcs`, so the documents written for a Frame or a Mapping that is not a FrameSet read back, in C and the port, as `AST__NOTMP`.

### Limits

The writer recurses over the Mapping it is given.
The reader's limits bound what a read can build, but a caller can build a deeper Mapping; the writer refuses with an error, rather than overflowing the stack, at the nesting the port's other recursive code already refuses or survives.
The builder finds which, and records any new limit in `constants.rs` and `PLAN.md` §6 as the reader's are.

## Tests and gates

1. **The write oracle.** Each case is an Object (a Native dump, or one the probe builds) and what C writes for it: the `.asdf` text, or a marker that C writes nothing and returns 0, or C's error.
   The port writes the same Object and must give the same bytes on macOS aarch64, where the capture is made; elsewhere numbers are compared within libm rounding, as the STC-S corpus's written text is.
   Cases: every object row of the YAML corpus (its `.native`), the hand-built Objects of `testyamlchan.c`, `tanSipWcs.txt` and `lsst_wcs.txt`, and cases aimed at each writer branch.
   No skip mode: a case the port cannot match is in a named exclusion list with its reason, and a companion test fails when it starts to match.
2. **Read-back.** Every document the oracle holds is read by the port and compared with the Native dump C reads back from it, or C's error.
   Every FrameSet read back also transforms points as the FrameSet written does, forward and inverse, within a stated tolerance (revision 1).
3. **`testyamlchan.c`.** The writing tests listed as waiting in `PLAN.md`'s tracker are ported.
4. **Settings.** Indent at its bounds and PreserveName on and off are oracle cases.
5. The gates of the project: `cargo fmt`, clippy, docs, `cargo test -p starlink-ast`, the fixture mirror, the archive build's tests, and `ast-bench bits --base main`, since the project touches FrameSet and MatrixMap (it reports every transform's output bits matching `main`).

## Left to the builder

- The exact set of targeted oracle cases, found by walking each writer's branches.
- Whether `libyaml-safer` is driven event by event or through a small adapter, and how its output buffer is turned into C's sink lines.
- The Rust names of what C calls `astMtrEuler` and `astFrameChain`, or their ports if they do not exist.

## Calls made in writing this, for the user to check

- The port-only oracle rather than C corpus expectations ("Approaches", 2).
- `write` never changes the Object written, where C leaves `NOTASDF` set; since `a5263afb` the mark records its direction and since `734d68ef` it is set only on the CmpMaps searched, and it changes no document.
- Defects other than crashes are mirrored.

## Revision history

### Revision 1, 2026-12-13: the read-back and the C tests landed

The read-back of goal 3 and test 2 holds for 532 of the 541 documents; the 9 others are named in `WRITE_READ_BACK_EXCLUDED` with their reasons, differences of the port's reader and simplifier from C's on documents the read corpus does not hold, and a chain of 120 Mappings the port's `MAX_YAML_NESTING` refuses.
A round trip of points was added to test 2: 333 of the 338 FrameSets read back transform points as written within a relative 1e-12, 11 of them on the inverse within a measured wider tolerance (`TRANSFORM_INVERSE_RELAXED`), and 5 are excluded (`TRANSFORM_ROUND_TRIP_EXCLUDED`), two by the open C defects recorded above.
"C reads back what it writes" in "C's defects" was false for those two and is corrected.
The writing tests of `testyamlchan.c` are ported under their C names (test 3); `test_native_encoding_roundtrip` alone waits for project 3, and four ported tests diverge from C in ways their file's header records.
The C fixes `ef9e3c8f..a5263afb` are listed for the maintainer in `docs/issues/2026-12-13-yamlchan-c-fixes.md`.

### Revision 2, 2026-12-13: the second defect round

The pin moved to `734d68ef`, whose nine commits after `a5263afb` fix the defects listed under "C's defects" at that pin; the port follows each, and the write oracle has 641 cases.
The read-back holds for 553 documents with 8 excluded, and the round trip of points for 346 of the 347 FrameSets read back, with `size-chain-120` excluded.
The two open defects of revision 1 are fixed, and "Two defects ... are open and mirrored" is replaced.

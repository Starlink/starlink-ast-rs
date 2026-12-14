# YamlChan fixes on the C reference branch

The port of the YamlChan ASDF writer was compared with the C library case by case (`crates/starlink-ast/tests/yamlchan_write_oracle/`), and every document C wrote was read back by C.
Each defect that comparison found in C was fixed on the reference branch, in the 52 commits `ef9e3c8f..734d68ef` of `reference/starlink-ast`, and the port follows each.
This note lists them for the maintainer, grouped by what they change, one line each.
The entries of `docs/issues/c-library-quirks.md` named after a commit hold the details: the C location, what was observed and the test that holds it.
The defects still open, each with a question for the maintainer, are the YamlChan entries in the first section of that file.

## Crash and sanitizer fixes

- `b431c141` Write an identity step between SkyFrames as an ASDF identity: writing such a step crashed.
- `9dfab813` Make a step whose Mapping cannot be written unwritable: a step between Frames that are not SkyFrames whose Mapping could not be written crashed the write.
- `e33f29e2` Initialise the component transforms of an ASDF compose or concatenate: a step that could not be written next to a SkyFrame annulled an uninitialised pointer.
- `9588edc3` Write an inverted PermMap with the permutation it uses: the writer read past a PermMap's arrays for a PermMap with constants, and wrote an inverted one with its stored permutation.
- `05c6b26e` Write a PermMap output that is bad for want of constants: the writer dereferenced a NULL array of constants.
- `f61c467a` Do not write a divide whose inverse cannot be written: writing such a divide crashed.
- `d1d070fb` Do not write a MatrixMap that has no matrix in the direction used: the writer wrote uninitialised memory as the matrix of an inverted singular MatrixMap.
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
- `ed58908c` A fixup of `ed58908c`.
- `a5263afb` Check a CmpMap again for an ASDF transform once it is inverted: a mark left by one write changed a later write of the same CmpMap.
- `d7ab7ea1` Mark after a failed ASDF match only the CmpMaps whose Mappings it searched, for the direction it searched them in: a component marked for the wrong direction, or never searched, was written differently as built, read from a Native dump, or after another write.
- `543e5e81` Keep the custom inverse of a conversion between radians and degrees, or of an identity, in an ASDF step: such a step was cancelled, merged or removed, and its inverse lost.
- `4cddbd61` Write each Frame axis's own default Symbol and Label: every axis with none set was given the default of the last such axis.
- `b8663202` Write a vector of one element, and the steps of a FrameSet of one Frame, as a sequence, as the schemas require.
- `90911314` Write the number of axes of a frame that lists no axis property as `naxes`, and read it: a FrameSet of one Frame read back with no axes.
- `2e257883` Write a WcsMap's axes in its own order: a WcsMap whose longitude axis is not its first was written with its axes in another order.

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
- `7683f234` A fixup of `7683f234`, to the YAML corpus README.
- `ce4a698a` Test a conversion that cannot be merged into a custom inverse that is a `compose`, in `test_write_merged_scaling`.

Each fix that changes behavior is held by a check in `ast_tester/testyamlchan.c` or a row of the YAML corpus; the port's `test_yamlchan_write`, `test_yamlchan` and `test_yamlchan_corpus` follow them.

## News fragments

Read from `git -C reference/starlink-ast show --stat` for each of the 52 commits: 36 add or change a file under `newsfragments/` and 16 do not.
`b0c6ee06` changes the fragment `c601f99a` added (`+yaml-number-text.bugfix`) rather than adding one.
The 16 without one:

- Changes of behavior with no fragment of their own: `05c6b26e` (a PermMap output bad for want of constants), `4b58fac5` (the change it corrects being unreleased), `34475bc7` (the `mapping` of a one-output `remap_axes` as a sequence), `d1d070fb` (no MatrixMap written without a matrix in the direction used), `e6288bd7` (the permutations of a divide's PermMaps checked), `c6568f2f` (a PolyMap with an empty output), `38140f2e` (a matrix whose bad value stands for a lost inverse), `0bd2b965` (`barycentricmeanecliptic` read) and `543e5e81` (the custom inverse of a conversion or identity kept).
  The maintainer may want a fragment for each, or to extend a related one.
- Fixups, to be squashed into the commit they amend, whose fragment then covers them: `7683f234` (of `7683f234`) and `ed58908c` (of `ed58908c`).
- Tests, corpus, documentation and build only: `2b02adc3`, `23bdd0a9`, `b39a7deb`, `f20cccc8` and `ce4a698a`.

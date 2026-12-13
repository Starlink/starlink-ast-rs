# YamlChan read oracle

ASDF documents the C library has read through a YamlChan, each beside what it gave, for the reads the YAML corpus (`tests/fixtures/yaml/`, a mirror of the C library's own) does not make.
Beside each `<name>.asdf` is one of:

- `<name>.native`: the Object read, as a default Channel writes it.
- `<name>.error`: the C name of the error code the read fails with on its first line, then each message the error reporting receives, one to a line, from the first after the context message that names the calling routine.

## `step_shape/`

Each document has a celestial frame on a step that is not the last, so the step's Mapping joins the inverse of the frame's unit scaling to the step's transform, the shape C builds with a shared, re-inverted Mapping.
`test_yamlchan::step_shape` reads them.

## `reader_branches/`

Each document reaches a branch of a YamlChan transform reader that no row of the YAML corpus reaches.
The documents are corpus documents with one property added, changed or removed: the sky projections the C reader takes from `direction` and from the defaults of their parameters, the two errors of a conic projection's parameters, the `cartesian_to_spherical` form of `spherical_cartesian`, the `celestial2native` and identity forms of `rotate3d` and one with `phi: 0`, `rotate_sequence_3d` without `rotation_type` and with too short an `axes_order`, `remap_axes` with a repeated input, an unused input, a given `n_inputs` and numbers of inputs the PermMap refuses, `constant` with no dimensions and with too many, `linear1d` with a zero slope, and `affine` with a matrix of one axis and a translation held as neither a quantity nor an ndarray.
The documents for the transforms that hold other transforms, and for the polynomials, are one-step documents written for the branch:
`compose` and `concatenate` with one transform, a `compose` with an empty `forward`, a `compose` whose transforms do not fit, one holding something that is not a transform, a `concatenate` that simplifies to one Mapping, and a `remap_axes` feeding a `concatenate` of polynomials that folds into one PolyMap or ChebyMap (with and without overlapping domains) or does not (mixed kinds, inputs not duplicated, inputs not copied to each polynomial, a component that is not a polynomial, and a polynomial of two outputs);
`fix_inputs` with two keys, with every input fixed, with integer values, with an ndarray of values, with the numbers of keys and values differing, with no keys, with no values, with string keys, with a negative key and with a third `forward` entry;
an explicit `inverse` whose numbers of axes differ, that folds into a PermMap (cyclic, and with constants), a PolyMap or a ChebyMap, that mixes a polynomial and an orthogonal polynomial, that equals the forward transform, that makes a TranMap, that has no forward transformation, and whose forward transform has none;
a transform with an unsupported major version, an unsupported minor version or a version that is not three numbers inside each of `compose`, `concatenate`, `fix_inputs` and an explicit `inverse` (`<class>-version-major`, `-minor` and `-format`), which C reports with the version error alone, a transform with no version inside a `compose`, which C follows with the compose's own error, a step whose frame has no version, which C reports twice;
steps whose Mappings do not fit, one whose transform gives no outputs before a celestial frame (`step-next-frame-does-not-fit`) and one whose celestial frame's axes do not fit its transform (`step-celestial-transform-does-not-fit`);
and `polynomial` and `ortho_polynomial` with coefficients as a list of lists (and ragged), as a scalar quantity, of three axes and all zero, with a domain, a window or both, with a domain equal to its window, an empty domain, a domain of the wrong size alone and with a window of the wrong size, a domain of strings, an orthogonal polynomial with no domain, a window only, a domain of zero width, and a non-unit window, which loses the domain (`docs/issues/c-library-quirks.md`);
`divide` with a `forward` that is empty, a scalar, or of one or three transforms, of strings, of numbers and of mappings that are not transforms, of transforms whose numbers of inputs differ, of a first transform with no outputs (an identity or a constant of no dimensions), and of a constant of no inputs before an identity of none, with an error or a version error (major, minor, format, none) in either transform, of an unsupported version itself, named, with an `inverse`, nested in another and in the inverse of another, inside a `compose`, of two and three dimensions (the three a `remap_axes` divided by one repeating its first input), and of two constants of one dimension;
`fitswcs_imaging` without each of its properties, with each of `crpix`, `crval` and `cdelt` as a scalar, as something that is not an ndarray, as an ndarray of no, one and three values, of two axes, not inline, of strings, of a version C refuses and holding a NaN, with `cdelt` zero, `crval` at the pole, at zero and at (180, -90), with `pc` of each wrong shape, flat, ragged, holding a NaN and rotated, with a projection that is not a sky projection, of another kind, of each version C refuses and with a bad direction, named, with an `inverse` and of each version C refuses;
and two documents for C behavior the port follows (`docs/issues/c-library-quirks.md`): a `polynomial` of twelve coefficient rows, which C read with its rows in the string order of their keys before `77f751b4` and now reads in order (`polynomial-twelve-rows`), and an `ortho_polynomial` of `polynomial_type: legendre`, which C reads as a Chebyshev polynomial (`ortho-polynomial-legendre`).

`test_yamlchan::reader_branches_match_c` reads every document and compares the result with its expectation, and `reader_branches_have_their_files` requires each document to have exactly one expectation and each expectation a document.
`rotate3d-phi-zero` differs from C in the last bit of four inverse matrix values and is listed in that test's `READER_BRANCHES_EXCLUDED`, with the `PLAN.md` §2 row that records it.

## `c_written/`

Each document is the ASDF the C library writes for a FrameSet that `ast_tester/testyamlchan.c` builds by hand and writes, captured by `tools/oracle_fixtures/yaml_write_probe.c`, which builds the same FrameSet: `fitswcs-handbuilt`, the chain of `test_fitswcs_imaging_handbuilt`, and `divide-handbuilt`, the divide of `test_divide_roundtrip`.
Beside each is what C reads back from it.
`test_yamlchan::fitswcs_imaging_handbuilt` and `test_yamlchan::divide_written_by_c` read them, so that the read half of each C test reads the document C writes, until the port writes ASDF itself; `test_yamlchan::c_written_documents_are_read` requires the directory to hold those two documents and their expectations.

## Comparison and capture

A dump is compared byte for byte on macOS aarch64, where the files were captured, and with numbers by AST's `astEQUAL` elsewhere; an error is compared exactly.

The expectations were captured with `tools/oracle_fixtures/yaml_read_probe.c` from the reference library on macOS aarch64, at upstream commit 36790646 or, for those added or changed later, 8a8f7e80, e8281a16 or (the `divide` and `fitswcs` documents) a88e7cae, or (`c_written/`) ef9e3c8f, whose library is a88e7cae's, and C gives the same for each at a88e7cae.
To recapture them, with `reference/starlink-ast` built with cmake into its `build/` directory:

```shell
./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh          # rewrite every expectation
./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh --check  # name each expectation that differs from C
```

The script also rewrites each document of `c_written/` as the C library writes it, and `--check` names each that differs.
A new document needs only its `.asdf`; the script writes its expectation, and for `c_written/` the document itself, from the write probe's case of the same name.

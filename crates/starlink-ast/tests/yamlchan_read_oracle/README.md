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

`test_yamlchan::reader_branches_match_c` reads every document and compares the result with its expectation, and `reader_branches_have_their_files` requires each document to have exactly one expectation and each expectation a document.
`rotate3d-phi-zero` differs from C in the last bit of four inverse matrix values and is listed in that test's `READER_BRANCHES_EXCLUDED`, with the `PLAN.md` §2 row that records it.

## Comparison and capture

A dump is compared byte for byte on macOS aarch64, where the files were captured, and with numbers by AST's `astEQUAL` elsewhere; an error is compared exactly.

The expectations were captured with `tools/oracle_fixtures/yaml_read_probe.c` from the reference library at upstream commit 804806f0, on macOS aarch64.
To recapture them, with `reference/starlink-ast` built with cmake into its `build/` directory:

```shell
./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh          # rewrite every expectation
./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh --check  # name each expectation that differs from C
```

A new document needs only its `.asdf`; the script writes its expectation.

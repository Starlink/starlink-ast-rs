# YamlChan NATIVE oracle

What the C library writes through a YamlChan in the NATIVE encoding for each `write` case of `cases.txt`, and what it reads back; and what it reads from each hand-written NATIVE document of a `doc` case.

## Cases

Each row of `cases.txt` is `<name> <kind> <full> <comment>`, separated by spaces, the comment being the rest of the line.
Lines starting with `#` and blank lines are not rows.

- `kind` is one of:
  - `write`: an Object C writes and reads back;
  - `write-read-error`: an Object C writes and cannot read back;
  - `doc`: a document C reads with `YamlEncoding` unset;
  - `doc-native`: a document C reads with `YamlEncoding` set to `NATIVE`;
  - `doc-asdf`: a document C reads with `YamlEncoding` set to `ASDF`;
  - `doc-reads`: a document C reads with `YamlEncoding` unset by three successive reads of one YamlChan, clearing the error of each read before the next.
- `full` is the `Full` attribute of the YamlChan that writes a write case's Object, `-1`, `0` or `1`; it is `0` for a document case.
- The comment says which branch the case reaches.
  The comment of a `write` case whose Object is a copy of a Native fixture starts with `from:<path>`, the path relative to `crates/starlink-ast/tests/`.

## Files

For a `write` or `write-read-error` case:

- `inputs/<name>.native` is the Object, as Native text.
  It is a byte copy of the fixture its comment names with `from:`, or else the Object `tools/oracle_fixtures/yaml_native_probe.c` builds under the case's name, written by a default Channel.
  The probe writes its own Object and the one it reads from this file and requires the same lines from both, so the file carries all that C writes.
  The `from:` fixture `programs/testyamlchan/lsst_wcs.txt` of the `frameset-full-*` cases is not in a default Channel's dump form: it has no comments, and has `Invert = 0` items that C's dump does not write.
  So those cases' `.readback.native` differ from their input; the probe compares each with the dump of the Object read from the input, not with the input's text.
  A `write-read-error` case has no `from:`: its file is C's dump of the Object the probe builds, which a Channel cannot read, so the probe writes the Object it builds.
- `<name>.yaml` holds each line C's sink received from a YamlChan whose `YamlEncoding` is `NATIVE` and whose `Full` is the row's, each followed by a newline.
- `<name>.readback.native` is the Object a YamlChan with `YamlEncoding` unset reads from those lines, written by a default Channel.
  A `write-read-error` case has `<name>.readback.error` instead, in the form of a document case's `<name>.error` below; the capture fails if C reads that case back.
  For a `write` case the probe requires that read to leave `YamlEncoding` set to `NATIVE`, to write the second write's lines as the first's, to leave the Object's Native dump unchanged, and to give an Object whose dump is the dump of the Object written; a case for which any of these fails is a C defect, and the capture fails.

For a document case, in `docs/`:

- `<name>.yaml` is the document, written by hand; `asdf-document.yaml` is a copy of `../fixtures/yaml/shift.asdf`.
- `<name>.readback.native` is the Object C reads, written by a default Channel, or
- `<name>.error` holds the C name of the error code on its first line, then each message the error reporting receives, one to a line, or
- `<name>.none`, an empty file, would mean the read gave no Object and no error; no case does that, as C reports `AST__NOTMP` when it finds no Object.
- `<name>.encoding` holds the YamlChan's `YamlEncoding` after the read, `ASDF` or `NATIVE`, or `unset` when it is not set.
  A `doc` case read as NATIVE leaves it `NATIVE`: C sets the encoding it detected from the document's tags when the attribute is unset.
- `<name>.warnings` holds the texts `astWarnings` returns for the YamlChan after the read, the value of `Warning_1`, then of `Warning_2`, and so on, each followed by a newline, for an item no class loader read.
  It is present only when the read leaves at least one warning, which a read that fails can do too (`truncated-in-object`); a case without it is one whose read leaves none.

For a `doc-reads` case, also in `docs/`, each read has the files of a document case above, with `<name>.read<n>` in place of `<name>` for the n-th read, counting from 1, except `<name>.encoding`, which holds YamlEncoding after the last read.
`two-documents` is the stream a YamlChan writes for two Objects: each `write` gives a document of its own, and no read gives either Object.

Every document reaches the YamlChan through a source function, so no file name appears in a message.
`string-newline` is a document, not a `write` case, because a Native dump cannot carry a newline; for the same reason the `.readback.native` of that case is not readable Native text.
C writes an infinite double as `.inf` or `-.inf`, and reads it as the text `inf`, which a Channel refuses as it does in a Native dump; `double-infinite` records the write and the read's error, and `docs/double-infinite-items` the read of a hand-written document.

## Comparison and capture

The files were captured on macOS aarch64 with the reference library at commit f5ba2a05, built with cmake into `reference/starlink-ast/build/` (`-O3 -ffp-contract=off`), and libyaml 0.2.7.
An AddressSanitizer build at `-O0` gives the same files.

To recapture, with the reference library built:

```shell
./tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh           # rewrite inputs/ and every case's files
./tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh --check   # name each file that differs from what C gives
```

A run fails when C does not write a case's Object or read it back faithfully, when a document case has no document, and when a file here belongs to no case.

## The crate's archive

The oracle is not in the crate's archive (`include` in `../../Cargo.toml`), as the write oracle is not.
A test that reads it therefore carries `#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]`.

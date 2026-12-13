# YamlChan write oracle

What the C library writes as ASDF through a YamlChan for each case of `cases.txt`, and what it reads back from what it wrote.

## Cases

Each row of `cases.txt` is a case name, then `key=value` fields; text from a `#` to the end of the line is a comment.

- `input=native:<file>` reads the Object from a Native dump with a default Channel, the path being relative to this directory.
  Most are in `inputs/`; the corpus rows read `../fixtures/yaml/`, the `testyamlchan.c` Native files `../fixtures/programs/testyamlchan/`, and the four `-rewrite` cases another case's `.readback.native`.
- `input=built` builds the Object in code, under the case's name, for the values a Native dump cannot carry: a NaN, an infinity or `-0.0` as a ShiftMap offset or a MatrixMap element, and `AST__BAD` as a MatrixMap element.
  `tools/oracle_fixtures/yaml_write_probe.c` holds the builders, and so the Objects of `inputs/`, which it dumps.
- `root=frameset|frame|mapping` is the class of the Object written, so the ASDF root key is `wcs`, `frame` or `transform`.
- `indent=<n>` sets the YamlChan's Indent, and `preservename=1` its PreserveName, for the write and for the read back.
- `expect=asdf|nothing|error` is the outcome: `astWrite` returned 1, returned 0 with no error, or set an error.
- `crash=<reason>` marks a case where the C library crashes or a sanitizer reports a defect in it during the write.
  Such a case has no files, and the recapture script names it and the reason instead of running it.
  Its `expect=` is provisional, since C gives nothing defined: `nothing` for the two cases the reference build returned 0 for, and `error` for the rest.
  The reasons are `simplifyasdf-clone-null`, `simplifyasdf-null-keymap`, `permmap-getoutperm-overflow`, `writepermmap-null-constants` and `writeasdfcompose-uninitialised-annul`, each an entry in `docs/issues/c-library-quirks.md`.

## Files

For `expect=asdf`, `<name>.asdf` holds each line C's sink received, each followed by a newline, so the empty line every document ends with is kept.
Beside it is `<name>.readback.native`, the Object a YamlChan with the case's PreserveName reads back from the document, dumped by a default Channel, or `<name>.readback.error`.
C reads back only a document whose root is `wcs`; one whose root is `transform` or `frame` gives `AST__NOTMP`, "No suitable object was found".

For `expect=error`, `<name>.error` holds the C name of the error code on its first line, then each message the error reporting receives, one to a line.
For `expect=nothing` there are no files.

A `.readback.error` holding only `NULL` would mean the read returned no Object and set no error; no case does that today.

## Comparison and capture

The files were captured on macOS aarch64 with the reference library at commit 2b02adc3, built with cmake into `reference/starlink-ast/build/` (`-O3 -ffp-contract=off`), and libyaml 0.2.7.
The numbers in a Native dump depend on the build: an AddressSanitizer build at `-O0` differs in the last digits of the inputs `affine-3d` and `matrixmap-3x3` and of sixteen read-back dumps.

To recapture, with the reference library built:

```shell
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh           # rewrite inputs/ and every case's files
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --check   # name each file that differs from what C gives
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --notes   # also print what the probe notes about each case
```

A run fails when a case's outcome is not its `expect=`, and when a file here belongs to no case.

The corpus inputs in `../fixtures/yaml/` are not in the crate's archive, as the C distribution leaves its YAML corpus out, so the corpus rows can run only from the source repository.

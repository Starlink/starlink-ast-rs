# YamlChan write oracle

What the C library writes as ASDF through a YamlChan for each case of `cases.txt`, and what it reads back from what it wrote.

## Cases

Each row of `cases.txt` is a case name, then `key=value` fields; text from a `#` to the end of the line is a comment.

- `input=native:<file>` reads the Object from a Native dump with a default Channel, the path being relative to this directory.
  Most are in `inputs/`; the corpus rows read `../fixtures/yaml/`, the `testyamlchan.c` Native files `../fixtures/programs/testyamlchan/`, and the four `-rewrite` cases another case's `.readback.native`.
- `input=built` builds the Object in code, under the case's name, for the values a Native dump cannot carry: a NaN, an infinity or `-0.0` as a ShiftMap offset or a MatrixMap element, and `AST__BAD` as a MatrixMap element.
  The `size-*` cases are built too, so that their large Objects are not kept as Native files.
  `tools/oracle_fixtures/yaml_write_probe.c` holds the builders, and so the Objects of `inputs/`, which it dumps.
- `root=frameset|frame|mapping` is the class of the Object written, so the ASDF root key is `wcs`, `frame` or `transform`.
- `indent=<n>` sets the YamlChan's Indent, and `preservename=1` its PreserveName, for the write and for the read back.
- `expect=asdf|nothing|error` is the outcome: `astWrite` returned 1, returned 0 with no error, or set an error.

## Files

For `expect=asdf`, `<name>.asdf` holds each line C's sink received, each followed by a newline.
Beside it is `<name>.readback.native`, the Object a YamlChan with the case's PreserveName reads back from the document, dumped by a default Channel, or `<name>.readback.error`.
C reads back only a document whose root is `wcs`; one whose root is `transform` or `frame` gives `AST__NOTMP`, "No suitable object was found".

For `expect=error`, `<name>.error` holds the C name of the error code on its first line, then each message the error reporting receives, one to a line.
For `expect=nothing` there are no files.

A `.readback.error` holding only `NULL` would mean the read returned no Object and set no error; no case does that today.

## Comparison and capture

The files were captured on macOS aarch64 with the reference library at commit 459ccd91, built with cmake into `reference/starlink-ast/build/` (`-O3 -ffp-contract=off`), and libyaml 0.2.7.
The numbers in a Native dump depend on the build: an AddressSanitizer build at `-O0` differs in the last digits of the inputs `affine-3d` and `matrixmap-3x3`, of eighteen read-back dumps, and of the times written by `corpus-frame-earth-location`, `corpus-obstime-byear` and `corpus-obstime-jyear`.

To recapture, with the reference library built:

```shell
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh           # rewrite inputs/ and every case's files
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --check   # name each file that differs from what C gives
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --notes   # also print what the probe notes about each case
```

A run fails when a case's outcome is not its `expect=`, and when a file here belongs to no case.

## Documents longer than libyaml's buffer

libyaml flushes its output buffer when it holds 16379 bytes, part way through a line.
C's sink is given whole lines whatever the flushes, so a long document has the lines any other has.
The `size-*` cases are documents as long as the buffer or longer: `size-poly-1639` (16379 bytes) to `size-poly-1642`, `size-poly-1700`, `size-poly-1700-dom4` and `size-poly-1650-dom7`, whose longer Domain moves the text after the first Frame's name, `size-poly-5000` (50828 bytes) and `size-chain-120` (68706 bytes).
C reads every one of them back.

## The crate's archive

The oracle is not in the crate's archive (`include` in `../../Cargo.toml`), and the corpus inputs in `../fixtures/yaml/` are not there either, as the C distribution leaves its YAML corpus out.
A test that reads the oracle therefore carries `#[cfg_attr(ast_dist_tier = "cutdown", ignore = "needs the source repository")]`.

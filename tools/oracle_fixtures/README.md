# Oracle fixture generators

Each `.c` file here builds against `reference/starlink-ast` and prints
captured outputs as Rust constant declarations. The output is copied
into the corresponding Rust unit test file once and committed alongside
the `.c` source — tests then run without requiring the oracle.

## Building

```
make
```

Builds every `.c` here and links against `reference/starlink-ast/build/libast.so`.

## Capturing fixtures

```
make linear_approx
./linear_approx > /tmp/linear_approx.rs
# inspect output, then paste into the corresponding test file
```

The output is formatted as a Rust `const` block intended to be pasted
into the relevant `#[cfg(test)] mod tests` in the ported function's
source file.

## Native-serialization round-trip corpus

`crates/starlink-ast/tests/fixtures/wcsconv/framesets/` is generated upstream, by
`reference/starlink-ast/ast_tester/gen_frameset_fixtures.c`, and mirrored here by
copying the tree. It used to be generated on this side by `gen_frameset_fixtures.sh`
driving two local probes, `head2ast` and `ast2ast`; both are gone with it, because
a corpus generated twice from two sources is a corpus that can disagree with
itself. `tools/fixtures/check_mirror.sh` is what asserts the two trees match.

The round-trip references that used to sit beside each simplify fixture as `.rt`
are gone too, along with `gen_roundtrip_refs.sh` that captured them. They existed
because reading a dump was not the identity in C: a subclass loader re-applied a
validated attribute through a clear-on-set setter and discarded the `IsSimp` card
`astLoadMapping` had just installed. Upstream `07d0cd2d` guards each clear on the
value actually differing, so a fixture is now its own round-trip reference.

## `unitnorm_probe` — what does C on *this* host compute here?

```shell
unitnorm_probe <fixture.map> <x1> ... <xN>
```

Reads one native-encoded Mapping, runs a single point through its inverse
transform (`N` = the Mapping's `Nout`), and prints the result with `BAD` for
`AST__BAD`.
Used to settle whether a recorded oracle value is a property of the C algorithm
or of the generator host's floating point: the reference corpus was captured on
arm64 macOS, and a value that this host's C library disagrees with is a
platform artefact rather than a port defect.
Its first use was the zero-norm case of
`simplify_fixtures/neg_unitnormmap_inv_fwd_diffcentre.map`
(`docs/issues/c-library-quirks.md`, "`UnitNormMap`'s zero-norm guard is defeated
by compiler multiply-add contraction").

## `gen_simp` — what does the pinned C emit for a simplify fixture?

```shell
gen_simp [-m] <in> <out> [comment] [indent]
```

Reads one native-encoded Object, calls `astSimplify` on it, and writes the
result. `comment` and `indent` are passed to the output Channel and default to
the Channel's own defaults (1 and 3), so a reference captured with either turned
off is reproducible. No row needs that now: upstream regenerated `lsst.simp`,
the one reference that had been captured with `Comment` and `Indent` off, with the
Channel's defaults, and the manifest's render-options column went with it.

`-m` replaces a FrameSet by its base->current Mapping before simplifying. Most
of the corpus's FrameSet fixtures were captured that way, so their reference is
a Mapping; a fixture whose reference is itself a FrameSet was captured without
it. `test_simplify_regression.rs` applies the same rule, keyed on the
reference's class.

This is the instrument behind every re-baseline in the simplify corpus, and
`check_corpus_fresh_simplify.sh` drives it over the whole set.

## `check_simplify_fresh.sh` — is the simplify corpus still the pinned C's output?

Captures every row of `crates/starlink-ast/tests/fixtures/simplify/cases.txt` from
the pinned oracle with `gen_simp` and classifies the difference. `gen_simp` links
upstream's `oracle_register_intramaps`, so the corpus's IntraMap fixtures load and
are compared like any other rather than being reported as structural drift:

- **card** — the reference has a different set of cards. It predates a library
  change; regenerate it with `gen_simp` and commit the regeneration in the same
  range as the pin move. Exits non-zero.
- **numeric** — the same cards with different values. The reference was captured
  on another platform. Leave the values alone: regenerating here would replace a
  cross-platform reference with this machine's libm. Where a residue falls
  outside the harness's token tolerance, license it per case in
  `test_simplify_regression.rs` and count it in `PLAN.md` §6.
- **structural** — a different class or nesting. Should never happen; treat as a
  bug in the driver or the manifest.

A negative fixture names its own input as its reference, and the input was never
simplified, so every `IsSimp` card the fresh capture carries is a stamp the
simplifier put on a Mapping it handed back. Those lines are dropped from both
sides for those rows and nothing else is —
`test_simplify_regression.rs` compares them the same way and gates the card
counts separately.

Run it after every move of the `reference/starlink-ast` pin, alongside
`check_corpus_fresh.sh`.

## Provenance rule

When a fixture's expected value changes (e.g., a captured number drifts
across reference rebuilds), regenerate ALL fixtures in the same module
and re-run the affected tests. Don't update one number by hand.

## `build_issimp_instrumented.sh` — watching C stamp `IsSimp`

The `IsSimp` card records that a Mapping was, at some instant, the entire
result of a simplification. When the port and C disagree about one, reasoning
about which call site stamped it has been wrong more often than right; the
script builds a copy of the pinned reference library that logs every
`astSetIsSimple` with a resolved backtrace, plus a `gen_simp` driver that reads
a native `.map`, simplifies it, and writes the result the way
`gen_simplify_fixtures.c` does.

```shell
./tools/oracle_fixtures/build_issimp_instrumented.sh /tmp/ast-instr
AST_LOG_ISSIMPLE=1 /tmp/ast-instr/gen_simp in.map out.simp 2> stamps.txt
```

`STAMP` lines carry the object address, class, shape and call stack, so a frame
reading `MapMerge + 216` inside `Simplify` identifies `cmpmap.c`'s self-simplify
head without guessing. `DUMPTAG` lines name the objects still carrying the flag
when the Channel writes them, which is how a stamp is matched to the card it
produces.

The submodule is never modified — the script copies the tracked files out and
patches the copy. Dropping the two instrumentation patches reproduces the stock
library, which is the build to use when generating oracle data: both produce
identical output over the whole `simplify_fixtures` corpus.

## `check_corpus_fresh.sh` — is the native corpus still what C produces?

Moving the `reference/starlink-ast` pin can invalidate committed references
without anything in this repo changing, and upstream will not notice because
their suite compares with `astEqual` rather than byte for byte.

```shell
./tools/oracle_fixtures/check_corpus_fresh.sh
```

Each drifting case prints as `<name> <verdict> <keyword-diffs> <value-diffs>`.
Cards and values are classified independently, so a stale card is never hidden
by a platform difference in the same file:

- `CARD-ONLY` — differs only in `IsSimp` cards. The reference predates a
  library change and must be regenerated. Exits non-zero.
- `MIXED` — `IsSimp` cards differ *and* values differ. Both causes are present:
  the cards are stale, and the reference was captured on another platform.
  Take the cards from a fresh capture and keep the committed values, which is
  what `merge_card_hunks.py` does. Exits non-zero.
- `NUMERIC` — identical keywords and identical `IsSimp` cards, last-bits value
  differences only. The reference was captured on another platform. Reported,
  tolerated.
- `STRUCTURAL` — the keyword sequence itself differs. Should never happen from
  an `IsSimp` or KeyMap change; investigate before regenerating anything.

Run this whenever the submodule pin moves. It belongs in the upstream-sync
protocol in `CLAUDE.md`.

## `check_probes_fresh.sh` — is each generated probe oracle still what C prints?

About 140 `crates/starlink-ast/tests/*_oracle/cases.rs` files are printed by the probes here, each built and run as its header documents.
`probes.tsv` lists them with how each is built (the Makefile, or one of the compiler lines in the script), where it runs and what it writes.

```shell
./tools/oracle_fixtures/check_probes_fresh.sh                       # compare every probe with its committed file
./tools/oracle_fixtures/check_probes_fresh.sh <probe>...            # only those
./tools/oracle_fixtures/check_probes_fresh.sh --capture <dir>       # write each probe's output to <dir>/<probe>
./tools/oracle_fixtures/check_probes_fresh.sh --write <probe>...    # replace the committed files; run cargo fmt after
```

Each probe prints `SAME`, `DIFFERS <n> lines`, `KNOWN <reason>`, `FIXED` or `FAILED <why>`, and `DIFFERS`, `FIXED` and `FAILED` exit non-zero.
A probe whose output matches only after `rustfmt` is `SAME`, since `cargo fmt` reformats the generated files it is not told to skip, and the `DIFFERS` count is against whichever of the two forms is nearer the committed file.
A named probe that `probes.tsv` does not list is `FAILED`; `test_probes_table` keeps the table listing every generated file.
The compiler lines name the libraries `ast_link` lists, less `libast_pass2`, which the cmake build does not make: PAL, cminpack, the Grf stubs (only the 3-D stubs for a probe that compiles `grf_log.c`, and only the 2-D stubs for one that compiles `grf3d_log.c`), the error library and, except on macOS, libyaml.
An executable linked against `libast.so` on Linux must resolve the library's own undefined symbols, which is why `-last` alone links on macOS and not there.
The error library is loaded whole, with `-force_load` on macOS and `--whole-archive` elsewhere, since nothing in a probe calls `astPutErr` directly; the probe headers give the macOS spelling.

A committed file that is known to differ from its probe names the reason in the `known` column of `probes.tsv`, and the probe then reports `KNOWN`.
Some were edited after capture (American spelling in comments, `-inf` written as `BAD_VALUE`), some probes print the time, a probe over the fixture tree misses fixtures added since its file was written, and some wait for the stage of a sync that ports the C behind them.
A known probe that matches again reports `FIXED` and fails, so that the change which regenerates or fixes its file also removes the entry.

To see what a pin move changed, capture at both pins and diff the directories; `AST_REFERENCE` points the script at a checkout of the old pin, built with cmake as for the reference library:

```shell
git -C reference/starlink-ast worktree add --detach <scratch>/ast-old <old pin>
# build <scratch>/ast-old into its build/ directory as reference/starlink-ast is built
AST_REFERENCE=<scratch>/ast-old ./tools/oracle_fixtures/check_probes_fresh.sh --capture <scratch>/old
./tools/oracle_fixtures/check_probes_fresh.sh --capture <scratch>/new
diff -r <scratch>/old <scratch>/new
```

Run it after every move of the `reference/starlink-ast` pin, alongside `check_corpus_fresh.sh` and `check_simplify_fresh.sh`.
A probe the pin changes is regenerated, whole, by the change that ports the C behind it.

## `recapture_wcslib_golden.sh` — are the wcslib golden values still what C computes?

`crates/starlink-ast/tests/wcslib_golden/projections.tsv` holds the results of the reference library's wcslib projections, which `src/wcslib/golden_tests.rs` compares the native projections against bit for bit.
The file carries its own test vectors, so it is the tool's input as well as its output.
The shared inputs (`FI`, `RI`), the parameter sets (`S`) and the inputs of the `X` lines are kept, and `recapture_wcslib_golden.c` computes every `A`, `E`, `F` and `R` line and every `X` result afresh, whatever the file held for it.
The header comment that names `reference/starlink-ast at <commit>` gets the commit the reference checkout is at.

```shell
./tools/oracle_fixtures/recapture_wcslib_golden.sh --check          # fail, showing the first differences, if the file is not a fresh capture
./tools/oracle_fixtures/recapture_wcslib_golden.sh                  # rewrite the file in place
./tools/oracle_fixtures/recapture_wcslib_golden.sh --output <path>  # write the capture to another file
./tools/oracle_fixtures/recapture_wcslib_golden.sh --compare        # run the golden test against a capture from this platform
```

Run it after moving the `reference/starlink-ast` pin if the range touches `wcslib/proj.c`, `wcslib/tpn.c`, `wcslib/wcstrig.c` or their headers (`proj.h`, `wcstrig.h`, `wcsmath.h`), and commit the rewritten file in the same commit range as the pin move.
After a pin move that touches none of them, only the commit in the header changes.

The script copies those six files to a scratch directory and builds them there with `-O3 -ffp-contract=off`, the flags the file's header records; the submodule is never modified.
`proj.c` includes the library's `src/memory.h` for `astSizeOf`, and that header needs the configured library, so the scratch copy has a three-line `memory.h` in its place and the tool defines `astSizeOf_`: every parameter array it hands to a projection holds `WCSLIB_MXPAR + 1` values.
The script stops if the checkout's `wcslib/` has uncommitted changes, because the commit in the header would not describe the capture.
`AST_REFERENCE` names a reference checkout other than `reference/starlink-ast`, and `--golden <path>` a file to read, and to check or rewrite, other than the committed one.

The values are those of the capture platform's libm, and the committed ones are those of macOS on aarch64.
On any other platform the script neither rewrites nor checks the file.
`--output <path>` writes that platform's capture, whose header names the platform, with the glibc version where the C library is glibc.
`--compare` is the check for such a platform: it captures to a temporary file and runs `projections_match_the_captured_wcslib_values` against it, through `AST_WCSLIB_GOLDEN`, in a debug and in a release build.
It passes when the native projections give, bit for bit, what the C gives on the platform it runs on.
No file of another platform's values is committed, because they change with the libm version as well as the platform.

The tool stops, naming the line, at a line of an unknown type, an unknown projection code, a malformed input or a line out of place.
A parameter set whose set-up starts or stops failing changes shape, between one `E` line and its `F`, `R` and `X` lines; the tool says so, and it cannot invent the `X` lines of a set that had only an `E` line.

## `recapture_erfa_pal_golden.sh` — are the PAL and ERFA golden values still what C computes?

`crates/starlink-ast/tests/erfa_pal_golden/roots.tsv` holds the outputs C gives for 180 to 900 calls of each PAL and ERFA routine the port uses, and `src/pal/golden_tests.rs` compares the port against them bit for bit.
The file's input columns are the test vectors.
The script builds the reference checkout's `palwrap.c`, calls each routine again on the inputs of every line, and writes the file with the outputs it got and with the reference commit in its header.
Nothing else in the file changes, so a run against an unchanged reference leaves it byte for byte as it was.

```shell
./tools/oracle_fixtures/recapture_erfa_pal_golden.sh --check                  # exit non-zero if the file is not what C gives
./tools/oracle_fixtures/recapture_erfa_pal_golden.sh                          # rewrite the file in place
./tools/oracle_fixtures/recapture_erfa_pal_golden.sh --output /tmp/roots.tsv  # write the capture somewhere else
./tools/oracle_fixtures/recapture_erfa_pal_golden.sh --compare                # run the golden test against a capture from this platform
```

`--check` prints how many lines differ, the numbers of the first few, and a count for each routine.
`--golden <path>` names a golden file to read, and to check or rewrite, other than the committed one, and `AST_REFERENCE` names a reference checkout other than `reference/starlink-ast`.
The checkout is only read: the objects go to a temporary directory.
A checkout with uncommitted changes to its PAL or ERFA sources is refused, because the header names the commit the values came from.

Run `--check` after every move of the `reference/starlink-ast` pin.
It always reports the header line, which names the old commit.
If that is the only line it reports, the routines give what they gave before, and a rewrite only records the new commit.
Lines of a routine are reported when the range touched `pal/`, `erfa/`, `palwrap.c`, `pal2ast.h` or `erfa2ast.h` in a way that changes results; rewrite the file and commit it in the same range as the pin move, and expect `roots_match_the_captured_c_values` to fail until the port follows the C.

The C is compiled `-O3 -ffp-contract=off`, the flags the file's header records, and both change results: at `3d3f255f`, 77 lines differ at `-O0` and 2947 with contraction left on.
The values also depend on the platform's libm.
The committed ones are macOS aarch64's, which is where the golden test runs, so on any other platform the script neither rewrites nor checks the file.
`--output <path>` writes that platform's capture, whose header names the platform, with the glibc version where the C library is glibc.
`--compare` is the check for such a platform: it runs `roots_match_the_captured_c_values` against the capture, through `AST_ERFA_PAL_GOLDEN`, in a debug and in a release build.
It passes when the port gives, bit for bit, what the C gives on the platform it runs on.
No file of another platform's values is committed, because they change with the libm version as well as the platform.

`recapture_erfa_pal_golden.c` maps each root to its C routine as `run()` in `golden_tests.rs` maps it to the port's, and a root it does not know is an error naming the line.
A new root needs an entry in both.
To add calls, write their lines with the inputs and any well-formed output, such as `nan`, and run the script: it replaces the outputs.

## `recapture_yamlchan_read_oracle.sh` — what does C read from each YamlChan oracle document?

`crates/starlink-ast/tests/yamlchan_read_oracle/` holds ASDF documents the YAML corpus does not have, in `step_shape/`, `reader_branches/` and `c_written/`, each with the C library's dump or error beside it; the directory's `README.md` gives the layout.
The documents of `c_written/` are those the C library writes for FrameSets `testyamlchan.c` builds by hand, which `yaml_write_probe.c` builds and writes.
The script builds both probes against the reference build, rewrites each document of `c_written/`, reads every document with the read probe, and writes each expectation afresh, or with `--check` names each document of `c_written/` and each expectation that differs and exits non-zero; either way an expectation with no document fails it:

```shell
./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh
./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh --check
```

## `recapture_yamlchan_write_oracle.sh` — what does C write as ASDF?

`crates/starlink-ast/tests/yamlchan_write_oracle/` holds, for each case of its `cases.txt`, the ASDF the C library writes through a YamlChan and what C reads back from it, or C's error; the directory's `README.md` gives the form of a case and of each file.
`yaml_write_probe.c` runs one case per process (`--case <cases.txt> <case> <directory>`), dumps the Objects it builds as Native files (`--dump <directory> <name>...`), and lists them (`--list`); with a case name and a file instead, it writes the two `c_written/` documents of the read oracle.
The script builds the probe against the reference build, dumps the inputs the cases read into `inputs/`, runs each case, and rewrites its files, or with `--check` names each input and file that differs and exits non-zero:

```shell
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --check
./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --notes   # also what each write changed in the Object's dump, and second writes that differ
```

To run the cases against a sanitizer build of the library, name its build directory and the flags:

```shell
AST_BUILD=<asan-build> PROBE_CFLAGS=-fsanitize=address,undefined ASAN_OPTIONS=detect_leaks=0 \
  ./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh --check
```

Expect such a build to differ in the last digits of a few Native dumps; the files were captured from the reference build.

## `recapture_yamlchan_native_oracle.sh` — what does C write and read in the NATIVE encoding?

`crates/starlink-ast/tests/yamlchan_native_oracle/` holds, for each `write` case of its `cases.txt`, the NATIVE YAML the C library writes for an Object and the Object C reads back from it (`<name>.yaml` and `<name>.readback.native`), and for each `write-read-error` case the YAML and the error of C's read back (`<name>.readback.error`).
For each document case (`doc`, `doc-native` or `doc-asdf`, read with YamlEncoding unset, NATIVE or ASDF) it holds a hand-written NATIVE or ASDF document, `docs/<name>.yaml`, with C's reading of it, the Object read (`.readback.native`) or the error (`.error`), the YamlEncoding the read leaves (`.encoding`), and the warnings it leaves (`.warnings`, written only when there are some, so `--check` also names a file C no longer gives or now gives); the directory's `README.md` gives the form of a case and of each file.
A `doc-reads` case is a document, such as a stream of two documents, read three times through one YamlChan with YamlEncoding unset; each read has the files of a document case named `docs/<name>.read<n>.*`, and the YamlEncoding after the last read is in `docs/<name>.encoding`.
`yaml_native_probe.c` runs one case per process (`--case <cases.txt> <case> <inputs> <directory>`), dumps the Objects it builds as Native files (`--dump <directory> <name>...`), and lists them (`--list`).
It fails a write case that C does not write, read back to the same dump, or write twice alike, as a C defect; a `write-read-error` case records the error of C's read back instead, and fails if C reads it.
The script builds the probe against the reference build, makes each write case's input in `inputs/` (a copy of the Native fixture its row names, or the Object the probe builds), runs each case, and rewrites its files, or with `--check` names each input and file that differs and exits non-zero:

```shell
./tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh
./tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh --check
```

`AST_BUILD` and `PROBE_CFLAGS` name a sanitizer build as for the write oracle; an AddressSanitizer build gives the same files.

## `check_yamlchan_gwcs.py` — do the documents C writes load in gwcs and transform as AST does?

The script builds `yaml_gwcs_probe.c` against the reference build, has it write each PermMap shape the probe knows (`yaml_gwcs_probe --shapes` lists them) and a few ordinary FrameSets as ASDF, with AST's values at a handful of points, and loads each document with the Python asdf package.
It evaluates the gwcs WCS, or the astropy model of a Mapping written alone, forward and inverse at the same points, and prints a table saying where each document was evaluated from and whether each direction agrees with AST.
C writes no `#ASDF_STANDARD` line, under which asdf registers none of gwcs's tags, so a document that fails as written is loaded again with a 1.5.0 and then a 1.6.0 standard line, and a FrameSet that still fails is evaluated through its Mapping written alone.
`--load-all <directory>` instead loads every `.asdf` file in the directory, as written and with each standard line, and lists each that fails with the first error asdf reports; the write oracle's directory is the natural argument.
It is run by hand, not by any test, with a Python that has asdf, asdf-astropy, astropy and gwcs; run it under `-I`:

```shell
<python> -I tools/oracle_fixtures/check_yamlchan_gwcs.py               # the table
<python> -I tools/oracle_fixtures/check_yamlchan_gwcs.py --keep <dir>  # also keep the documents and values
<python> -I tools/oracle_fixtures/check_yamlchan_gwcs.py --load-all crates/starlink-ast/tests/yamlchan_write_oracle
```

## `build_hardening_probe.sh` — what does C report for a corrupt dump?

`hardening_probe.c` includes one of the C hardening tests (`testcorruptinput.c`, `testloaderhardening.c`, `testframeperm.c`, `testframesetload.c`, `testdssmap.c`) whole, with its `main` renamed, and records every dump the test reads with `astFromString`, the status C is left with and each message it reports during the call.
`build_hardening_probe.sh` builds it once per test and prints `crates/starlink-ast/tests/hardening_oracle/cases.rs`, which `test_hardening_oracle.rs` replays through the port:

```shell
./tools/oracle_fixtures/build_hardening_probe.sh > crates/starlink-ast/tests/hardening_oracle/cases.rs
```

The tests print to stdout and stderr themselves, so the probe writes the cases to file descriptor 3.
`check_probes_fresh.sh` runs it through its `ctests` recipe.

## `load_one` and `hardening_replay` — do the port and C read a corpus alike?

`load_one.c` reads every Object from one file with the C library, as a Native dump or as FITS header cards, and prints each message C reports, each Object read, and the error or end it reached.
`hardening_replay` (in `crates/ast-oracle-tests`) runs it and the port, which prints the same lines, on every file of a directory, each in a child process limited to 20 seconds, and reports the files they read alike, those they read differently, those the port refuses by a limit of its own, and those C or the port crashes or hangs on:

```shell
cd reference/starlink-ast/build
cc -O2 -I. ../../../tools/oracle_fixtures/load_one.c -L. -last -lm -Wl,-rpath,$PWD \
   -o ../../../tools/oracle_fixtures/load_one
cd ../../..
cargo run --release -p ast-oracle-tests --bin hardening_replay -- fuzz/corpus/native_read
cargo run --release -p ast-oracle-tests --bin hardening_replay -- fuzz/corpus/fitschan_read_write --fits
cargo run --release -p ast-oracle-tests --bin hardening_replay -- --one <file> [--fits]   # the port's side alone
```

Two readings are the same when they give the same Objects, or the same messages in the same order and the same error.
C cuts text at a byte count, which can split a character; a C line that differs from the port's only by the half character before `...` or at its end counts as the same.
A port-only limit is recognized by its message (`PORT_ONLY_LIMITS` in `hardening_replay.rs`), so add a new limit's message there.
There is no MOC mode: a MOC read is not a Native dump.
The differences it found in the fuzz corpora of stage 5 of the `fe26cc9b` sync that are not yet fixed are `PLAN.md` rows ("The order of the errors of a corrupt dump" and "FITS read error parity").

## `build_simplify_trace.sh` — watch C simplify

When a question is "does C reach this node, and in what state?", reasoning about
the call graph has been wrong more often than right.
One instrumented build answers it for any Mapping:

```shell
./tools/oracle_fixtures/build_simplify_trace.sh <scratch>/ast-trace
AST_TRACE=1 <scratch>/ast-trace/gen_simp in.map out.simp 2> trace.txt
```

Three dispatchers in `mapping.c` cover every class:

- `SIMPLIFY-ENTER class= issimp= dns= inv= nin= nout=` — every `astSimplify_`,
  with the state it was entered in. A following `SIMPLIFY-WALLED` means the
  `IsSimple` bit short-circuited it.
- `MAPMERGE class= where_= series= nmap= issimp= inv=` — every nomination: which
  class was offered to `MapMerge`, at which index and in which mode.
- `MAPMERGE-RESULT class= result= nmap=` — what the nomination returned (`-1`
  for nothing) and the list length after it.
- `MAPLIST class= series= invert= nmap_in=` — every decomposition.

The `cmpmap.c` merge loop and `MapMerge` head add the list itself:

- `MERGE-LIST depth= nominated= series= nmap= list=[ Class(eff[,s]/oN) ... ]` —
  the whole list as each element is nominated: each entry's class, the direction
  it is applied in, `,s` if it carries `IsSimple`, and its own `Invert`.
- `NOMINATE-SKIP depth= nominated= frozen=` — an element passed over, frozen or
  (with `frozen=0`) excluded by a restricted simplify.
- `FREEZE depth= modified= class=` — the oscillation check froze an element.
- `CMPMAP-HEAD depth= where_= simpler= new=` — a nominated CmpMap simplified on
  its own, and whether that changed it.
- `CMPMAP-SPLIT depth= where_=` — a nominated CmpMap was replaced in the list by
  its two components.

`depth` counts the nominations enclosing this one, so an inner merge loop run by
simplifying a nominated CmpMap reads as one level deeper. A CmpMap's class is
written `CmpMap[series]` or `CmpMap[parallel]`.
Output is also indented by simplify depth, so a subtree's whole route reads as a
block.
This settled PLAN.md §10.14 after three wrong diagnoses from reading dumps: the
trace showed C nominating the node everyone assumed it skipped, and entering it
at a different orientation, which was the real difference.

The submodule is never modified — the script copies the tracked files out and
patches the copy.

## Diffing the port against C

The port emits the same events as `tracing` events under its `tracing` feature,
from `simplify::trace` in `crates/starlink-ast/src/mappings/simplify.rs`, on the
target `ast::simplify`, with the same names and fields in the same order.
The `simp_one` example installs a subscriber that prints them, so once each
side's prefix is stripped the merge events diff line for line:

```shell
AST_TRACE=1 <scratch>/ast-trace/gen_simp in.map /dev/null 2> c.txt
cargo run -q -p starlink-ast --features tracing --example simp_one -- in.map 2> port.txt >/dev/null

EV='MERGE-LIST|MAPMERGE|CMPMAP-|NOMINATE-SKIP|FREEZE'
grep -E "$EV" c.txt    | sed -E 's/^ +//'                 > c_ev.txt
grep -E "$EV" port.txt | sed -E 's/^ *(DEBUG|TRACE) +//'  > p_ev.txt
diff c_ev.txt p_ev.txt
```

The first differing `MERGE-LIST` is usually the answer: a divergence in list
order, orientation or tags shows there before it shows in any result.
The stored orientation (`/oN` and `MAPMERGE inv=`) differs wherever C's
shared-pointer `Invert` history does, which the simplify corpus licenses per
case in `SHARED_INVERT_HISTORY_LICENSED`; strip it with
`sed -E 's#/o[01]\)#)#g; s/ inv=[01]$//'` to compare the rest.
`SIMPLIFY-ENTER` is not part of the diff: the port's carries a `site` field
naming the call site rather than C's `dns`, so a divergence names the function to
look at.

`MAPMERGE-RESULT` tells a productive nomination from one that declined. Counting
those on each side is what identified PLAN.md §10.3: C's nominations succeed 23
times in 96, the port's 15 in 149, and the whole difference is WinMap.
The `MERGE-LIST` diff is what found the cmpmap.c:1677-1734 split, the per-object
`Frozen` flag and the WinMap distribution shortcut together, after porting any
one of them alone had regressed the corpus.

`RUST_LOG` selects the level: `ast::simplify=debug` (the default the example
installs) gives everything above; `ast::simplify=trace` adds the higher-volume
decomposition lines, matching C's `MAPLIST`.

The port emits `MAPMERGE` and `MAPMERGE-RESULT` in `dispatch_map_merge`, its counterpart of C's `astMapMerge` dispatcher.
A merge that hands off to another class's `MapMerge` must go through `dispatch_map_merge` wherever C goes through `astMapMerge`, as `ShiftMap`'s delegation to `WinMap` does (shiftmap.c:706).
Calling the class's merge directly skips the dispatcher's `DoNotSimplify` check and both events, so the two streams drift apart at that point.

Both sides are permanent. Add an event to both rather than a temporary print:
re-adding instrumentation each time a question of this shape came up is what let
three wrong diagnoses of §10.14 stand.

## Timing Moc construction

`stcs_moc_probe.c` builds a Moc of every STC-S corpus document at orders 8, 10 and 12 with the C library and prints one timing row per Moc to standard error.
`crates/starlink-ast/examples/stcs_moc_time.rs` prints the same rows for the port's `Moc::add_region`, to standard output, so that the three engines' rows compare.
Each row is `document`, `order`, `setting` (`default` or `exhaustive`), `seconds` (the wall time of the add alone), `moclength` and `xor` (the Moc length of the default Moc XOR the exhaustive one, `-` on a `default` row).

```shell
tools/oracle_fixtures/time_stcs_moc.sh <pr-worktree or -> <out.tsv> [exhaustive-max]
```

builds the probe against `<pr-worktree>` (engine `c-pr`) and against the reference submodule (`c-pin`), checks that each binary resolves every `libast` to its own `build/` directory, builds the example (`rust`), runs the three from `crates/starlink-ast/tests/fixtures` and writes one table to `<out.tsv>`.
A `<pr-worktree>` of `-` leaves out the `c-pr` engine, so that the port is timed against the pin alone; the header's `pr=` then reads `-`.
The table opens with header lines naming the commits, the machine, the load before and after, the compiler and the C build, then one row per engine, document, order and setting.
The exhaustive maximum defaults to 12 and must be at least 8.
Each C checkout timed must already be built with cmake.

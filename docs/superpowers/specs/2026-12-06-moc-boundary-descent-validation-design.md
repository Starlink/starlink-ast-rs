# Design: validating and porting the astAddRegion boundary descent (Starlink/ast PR 124)

Date: 2026-12-06.
Branch: `u/timj/moc-boundary-descent-validation`, off main.
Status: approved 2026-12-06, with the sequencing decided: C defects are fixed in the pull request before the port starts, and the pull request merges before this branch does.
Stage 2, the port, landed on 2026-12-07.

## Intent

Starlink/ast pull request 124 (`u/timj/moc-boundary-descent`, head `380ff80f`, open) rewrites how `astAddRegion` searches for the HEALPix cells of a Region.
Instead of classifying each coarse cell from nine test points and passing corner knowledge down, it samples the Region's boundary mesh, marks the cells the boundary passes through at every order, subdivides only those, and tests one cell center everywhere else.
The result is meant to be the exact center rule at any MinOrder (the cells whose centers the Region contains), so MinOrder only affects the time taken.
Its design is `docs/superpowers/specs/2026-12-05-moc-boundary-descent-design.md` in the C repository at that head.

The user wants the change validated here before it merges upstream, because this repository has two things the C repository lacks: an independent center-rule oracle built on cdshealpix, which already checks every corpus Moc cell for cell, and the egui demo, which times `Moc::add_region` and shows the cells.
The port's `Moc::add_region` still mirrors the old search, so the Rust Moc must adopt the new algorithm for the demo to measure it.

## Why now

The pin `reference/starlink-ast` is at `82aabf65`, master with PR 123 merged.
PR 124 is complete and green in CI and waits only on this validation.
The port's STC-S corpus checks today compare AST's Moc with the center rule only with MinOrder equal to MaxOrder, because the old default search could miss cells; with PR 124 the default search must agree too, which makes the corpus a direct test of the C claim.

## Goals

- Every corpus sky document's Moc from the PR-head C library, at the default MinOrder and at MaxOrder 8, 10 and 12, equals the center-rule set cell for cell, or the disagreement is reported as a finding for the C pull request with a reproducer.
  The center-rule set comes from cdshealpix: at order 8 from every cell center on the sky, as the corpus test has it today; at orders 10 and 12 from the CDS bracket, whose boundary band is the only place a center test is needed, for the documents the moc crate reads.
  The rows the moc crate refuses are held at orders 10 and 12 to C's own exhaustive setting, which the probe records for every row and order.
- For the documents made of Circles alone, under Not, Union, Intersection and Difference, C's Moc also equals the CDS center mode at orders 8, 10 and 12: cdshealpix's `cone_coverage_centers`, the cells whose centers the cone holds by CDS's own arithmetic, combined by the moc crate's set operations.
  cdshealpix has a center mode for cones only, so the other shapes rest on the predicate oracle, whose cone case the CDS center mode checks in turn.
- Timings of the PR head against master for the corpus at those orders, default and exhaustive, in a table the user can quote in the pull request.
- Findings reach the C work as they are found: the user relays them to the agent working in the C clone, or that agent is messaged directly once it is listed.
- The Rust `Moc::add_region` adopts the algorithm, mirroring the C control flow function for function, and is held bit for bit to the PR-head C library's cell lists.
- The port's corpus check then holds the default search to the center rule as well as the exhaustive one, the sixteen new `testmoc.c` checks have Rust counterparts, and the two fifty-cell tolerances in `test_moc.rs` go to zero as they do in C.
- The demo shows the new algorithm's time in its status line as it does today, so the user can compare orders and the MinOrder = MaxOrder setting by eye.

## Non-goals

- Changing the corpus's `.moc` or `.fullin.moc` files: they are the CDS crate's output and the PR does not affect them.
- Porting the pixel-mask path's nine-point classification anew: the PR keeps it for `regtype` 1 and so does the port.
- A Java port, or any change to the C code from here: C changes are findings for the pull request's author.
- Moving the pin to the PR head: the pin stays at master until the PR merges.

## Anti-goals

- A port that gets the right cells by a different route.
  The point of porting is to find where the C algorithm is wrong, so the port must follow the C control flow, including its fallbacks and its gore handling, and a disagreement with the oracle must be traceable to a C line.
- A comparison with a tolerance.
  The claim under test is exactness, so every comparison is cell for cell with zero differences, and a case that cannot be compared goes in a named exclusion list with its reason, never in a skip.
- A finding reported from the port alone.
  A disagreement between the port and the oracle is a C finding only once the PR-head C library reproduces it; the C probe's output is the arbiter.

## Constraints

- The pin stays at `82aabf65`; the PR head, `380ff80f` when this was written, is built in a scratch worktree of the submodule (`/lscratch/timj/ast-pr124`, cmake, the reference build's options), and the head captured is cited by hash wherever its output is recorded.
  When a finding is fixed and the PR moves, the worktree is checked out at the new head and rebuilt, the probes are recaptured with the one script, and the citations follow; nothing is frozen at `380ff80f`.
- A C probe that runs against the PR head reports differences from the pin in `tools/oracle_fixtures/check_probes_fresh.sh`; its `probes.tsv` row records the drift as known, with the reason, until the pin moves past the merge.
- `/sdf/home/t/timj/WORK/ast`, the clone another agent works in, is never touched; its session is messaged, or the user relays.
- The fixture tree `crates/starlink-ast/tests/fixtures/stcs/` is mirrored from the C repository and does not change here; new expectations live in generated `tests/*_oracle/cases.rs` modules as the other probes' do.
- The CDS crates (`cdshealpix`, `moc`, `stc-s`) are used only in `starlink-ast` tests.
- Rust mirrors C control flow; no threshold, tolerance or iteration count without a C line; rendered docs carry no C file or line citations; one sentence per line and American spelling in prose; every commit ends with the two attribution paragraphs; never push.
- Running the probes needs `LD_PRELOAD` of the build's `libast_pal.so.9` and `libast_cminpack.so.9`, since the conda environment's copies otherwise load first.

## Approaches

1. **Check C first, then port** (chosen).
   A C probe prints the PR head's Mocs for the corpus; a Rust test holds them to the center rule; C findings come out in a day with no port bugs in the way; the probe's output is then the port's bit-exact oracle.
2. **Port first.**
   Mirror `moc.c` into `moc.rs` and run the existing oracle on the port.
   Findings come later and each disagreement must first be sorted into a C defect or a port defect.
3. **Validate C without any port.**
   Stage 1 alone.
   It answers the upstream question but leaves the demo measuring the old algorithm and the port behind C, so the user ruled it out.

## The design

The work is two stages with one design.
Stage 1 validates the C library; stage 2 ports it.
Each stage gets its own implementation plan.

### Stage 1: the C probe and the center-rule check

**The build.**
`/lscratch/timj/ast-pr124` is a detached worktree of the submodule at `380ff80f`, configured with the options of `reference/starlink-ast/build/CMakeCache.txt` (less `AST_CPP` and the compiler flags, which the conda environment pollutes) and built with cmake.
The reference build at the pin stands for master.

**The probe.**
`tools/oracle_fixtures/stcs_moc_probe.c` reads `crates/starlink-ast/tests/fixtures/stcs/corpus.txt`, and for every row whose document reads to a Region through an `StcsChan` with `StcsArea` set (the fourteen rows of `NOT_A_REGION` are skipped by the reader's own answer, not by a list in the probe), builds a Moc at MaxOrder 8, 10 and 12 with MinOrder left at its default, and prints Rust source for `crates/starlink-ast/tests/stcs_moc_oracle/cases.rs`: `(name, order, MinOrder as reported, MocLength, the Moc's cells)`.
A Region that `astAddRegion` makes no Moc of, the nine `NOT_A_SKY_AREA` rows (CART2 Boxes and Ellipses, time-only and spectral-only documents) and the Earth-frame row `geo-c`, is printed as a row with no cells and the error C reports, so that no row leaves the comparison unnoticed and the Rust test can check that the oracle refuses it too, as the corpus test does.
The probe builds each document's Mocs in a child process, because the library crashes on one document (`geo-c`, a SkyFrame whose System is Unknown, which `astAddRegion` dereferences after a failed conversion, at the pin as at the PR head); a crash is recorded as a no-Moc row carrying the signal, is a finding in itself, and turns into C's error message once C is fixed, so the capture notices the fix.
The cells are printed as the string MOC `astGetMocString` gives (`8/1-3 9/16-20 ...`), which is small for the AllSky rows and readable for the rest; the Rust test reads it back through the port's `MocChan` and compares it as a range MOC built from its `(order, npix)` cells (`common::stcs_oracle::moc_ranges`); only order 8 is ever flattened, since a near-whole-sky document has 201 million cells at order 12.
It also builds each Moc with MinOrder equal to MaxOrder at orders 8 and 10 and prints the two Mocs' XOR length, so the file records C's own exactness claim per row, as `testmoc.c` does case by case.
The exhaustive setting costs about a minute and a half per document at order 12 in the PR head (its news fragment gives 93 seconds for the headline document), an hour over the corpus, which `check_probes_fresh.sh` runs too often to carry; order 12's exhaustive setting is left to the timing script, which runs it once in the background and records its time and its XOR length against the default Moc in the perf table, where the report quotes them.
Timings go to standard error as a tab-separated table (`name`, `order`, `setting`, seconds), not into the fixture; a small script runs the probe against the PR build and the reference build and writes `docs/perf/<date>-moc-boundary-descent.tsv`.
The probe gets a `probes.tsv` row whose `known` column says the file was captured at `380ff80f` ahead of the pin.
The header of the generated file cites `380ff80f`.

**The Rust test.**
A new test in the regions area program, `test_stcs_moc_oracle.rs`, walks `stcs_moc_oracle::CASES` and for each row:

- checks that C's XOR length is zero at orders 8 and 10, so that C's default search agrees with its own exhaustive one, and
- computes the center-rule set at the row's order and requires it to equal C's cells exactly, printing the differing cells with their centers on failure as the corpus test does, and
- for a document the CDS center mode covers, computes that set with `common::stcs_oracle::cds_center_cells` and requires it to equal C's cells exactly too; the documents it covers are a named list, so a shape that gains a center mode in a later cdshealpix is noticed.

The center-rule set is computed two ways, by order.
At order 8 it is `common::stcs_oracle::center_rule_cells`, which tests every one of the 786,432 cell centers on the sky, as the corpus test does today.
At orders 10 and 12 that enumeration is out of reach (201 million centers at order 12, about 8 GB as the oracle stores them, and as many predicate calls per document), so a second oracle function in `common::stcs_oracle` builds the set from the CDS bracket of `cds_bracket`: the full-in cells, every one of whose centers is inside, plus those cells of the overlap set not fully inside whose center the same predicate holds.
At orders 10 and 12 every set is a range MOC: the band is the overlap set minus the full-in set, flattened and center-tested, then re-ranged and joined with the full-in set, and comparisons are an empty symmetric difference.
Its cost grows with the length of the boundary, not the area, and it leans on the moc crate's coverage only for the claim the corpus test already leans on, that the overlap set holds every cell whose center is inside.
The rows the moc crate refuses have no bracket; in the corpus these are the three Box documents of cds-moc-rust issue 19 (`compound-union`, `adass2010-figure1`, `nested-intersection-difference`), which go in a `NO_BRACKET` list with that reason, and C's XOR check is their only test at orders 10 and 12; the rows whose unit is not degrees, `position` and the AllSky rows turned out to be covered by other lists (`EMPTY_AT_ORDER` for `circle-arcsec`, `CENTER_RULE_EXCLUDED` for the rest).
The rows the corpus test already excludes from the center rule keep their exclusions, carried into a `CENTER_RULE_EXCLUDED` list in the new test with the same reasons: the four AllSky rows, whose Moc C leaves empty (upstream issue 116), and `position`, whose point contains no cell center.
Each excluded row still asserts the property the exclusion names (an empty Moc), and a companion test fails when an excluded row starts agreeing or a bracket-less row gains a bracket.
A row printed with no cells must be one the oracle refuses too, by the `NOT_A_SKY_AREA` list carried over from the corpus test with its reasons.
A row whose C cells differ from the center rule is a finding: it goes in the report with the differing cells, and into a `C_FINDINGS` list with the finding's number as its reason, whose companion test fails once C agrees, so that the recapture after the upstream fix removes the entry; the oracle and the test are never changed to make it pass.
The test ignores `stcs_moc_oracle` rows for a `name` the corpus no longer has, as a hard failure, so the generated file cannot go stale silently.

**The report.**
`docs/reports/2026-12-06-moc-boundary-descent-validation.md` records the method, the timing table, every disagreement with its cells, and the C defects found, numbered, each with a reproducer in C terms (document, order, the cell and its center), and is kept current through stage 2.
Findings are also sent, as they are found, to the agent working in the C clone, through the user or by message, in the same numbered form.

**Timing the port today.**
The timing script also times the port's `Moc::add_region` as it stands, the old search, on the same documents and orders, default and exhaustive, against the pin's C library, so the gap before porting is known and a stage 2 result can be read against it.

**When the PR moves.**
Stage 2 starts when every stage 1 finding is closed in the pull request, fixed or ruled not a defect by the user, and ports the head at that time; a finding fixed during stage 2 means a recapture with the one script and a re-port of the functions the fix touched.
The user has decided that C defects are fixed first, so the port never carries an open finding.

### Stage 2: the port

**The algorithm.**
`crates/starlink-ast/src/regions/moc.rs` adopts the PR's `AddRegion`, `PutBox` and `PutCell` and the seven new static functions (`ParentIndex`, `BoundaryMesh`, `MeshLength`, `BoundaryKeys`, `InBoundary`, `MeshScale`, `UsedChildren`), function for function, including the leaf walk through `astDecompose` with the composed Mappings, the MeshSize clamp to at least 200 before the bounds, `MESHMAX` of 2^21, the mean-spacing rule, the dilation radius, the fallbacks to the old nine-point path and the gore handling through the existing `xph_cell_gore` and `hpx_cell_used`.
`put_cell` keeps the nine-point path for pixel masks.
The `MinOrder` documentation changes as the C prologue does: MinOrder affects time only, and MinOrder at or above MaxOrder tests every cell.

**The oracles.**
`stcs_moc_oracle` gains a second use: the port's Moc at the default MinOrder must equal C's cells exactly for every row at orders 8, 10 and 12, and with MinOrder equal to MaxOrder at order 8.
The exhaustive setting at orders 10 and 12 is a minute or more per document in C and longer in a debug test, so it runs in the release-build timing example for the headline document, whose XOR length and time the report records.
`region_moc_add_oracle/cases.rs` is regenerated from the PR-head build (its probe cites `380ff80f`, and `probes.tsv` records the drift as known) because the new algorithm changes a few cells of the existing cases at the default MinOrder; the commit that regenerates it names which cases changed and by how many cells, checked against the center rule where the case is a sky Region.
The corpus test `test_stcschan_corpus.rs` extends its center-rule check to the default MinOrder.

**The tests.**
The sixteen new `testmoc.c` checks become Rust tests in `test_moc.rs`, each the default search against the exhaustive one as in C, with `checkStcsFigure`'s measured constant taken from the PR head.
The two `ndiff <= 50.0` tolerances become exact equality.
`cap_` fixtures and other Moc expectations that the C commits say changed are regenerated from the PR head in the same change, each named.

**Performance.**
`ast-bench` does not time `add_region`; the demo's status line does.
The report gains the port's times beside C's for the headline document (`adass2010-figure1`) at orders 8, 10 and 12, default and exhaustive, measured in a release build of the demo's `moc` subcommand and of a small timing example, so the user has numbers without a display.
The hot-path rule of `CLAUDE.md` does not apply here, but the port's general target of being within ten percent of C does.
It is measured at the default MinOrder, the setting users hit, on the headline document at orders 8, 10 and 12, a Release C build against a `--release` Rust build on the same machine; the exhaustive setting's times are recorded beside them, not held to the target.
The stage 2 plan carries a performance task for the case the port misses the target; bit-exactness limits that task to costs outside the algorithm, such as allocation and the composition of Mappings in the leaf walk.
A gap that remains after it is written into the report for the user to rule on, never hidden.

**After the merge.**
The pull request merges before this branch does, by the user's decision.
Stage 2's branch is complete when its tests are green against the head it ports; it then waits for the merge, the pin moves to the merge commit, the two `known` rows in `probes.tsv` are removed, the `AST_HEAD` value in the `env` column of the `stcs_moc_probe` row (and of the regenerated `region_moc_add_probe` row) is changed to the new pin before the recapture, since `cases::HEAD` prints whatever it says, the probes are recaptured against the pin with `check_probes_fresh.sh` clean, and the report notes the merge commit, all on this branch before it merges.

## Tests

Stage 1: `test_stcs_moc_oracle.rs` (C against the center rule, every center at order 8 and the bracket band at 10 and 12, and against the CDS center mode where it applies, exclusions with companions, no-Moc rows against the oracle's refusals, stale-row failure); the bracket-band oracle and the CDS center mode against `center_rule_cells` at order 8 for every row each covers, which is each oracle's own test; the probe's own XOR check at orders 8 and 10 and the timing run's at 12; the timing script's output checked into `docs/perf/`.
Stage 2: the port against `stcs_moc_oracle` (default MinOrder at 8, 10 and 12; exhaustive at 8) and the regenerated `region_moc_add_oracle` bit for bit; the sixteen ported checks; the corpus center-rule test at both MinOrder settings; the whole `starlink-ast` suite green.

## Left to the builder

- The probe's layout and its Makefile recipe, following `region_moc_add_probe.c`.
- Whether the timing script is a shell script beside the probe or a mode of the probe.
- The name of the bracket-band oracle function, and whether the Box rows gain a bracket of their own from cdshealpix's zone coverage, the shape of an AST Box in a SkyFrame, or stay in the bracket-less list.
- The Rust module and function names in the port, as long as each C function keeps a Rust counterpart at the same granularity and a `// C: moc.c <name>` comment.
- The exact order of the stage 2 commits, which the plan fixes.

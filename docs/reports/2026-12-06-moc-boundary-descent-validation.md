# Validation of the astAddRegion boundary descent (Starlink/ast PR 124)

Date: 2026-12-06.

Captured from Starlink/ast `380ff80f`, the head of pull request 124, against the pin `82aabf65` (master).

Pull request 124 merged as `2cdc7ceb` on 2026-12-06, with Finding 1 fixed in `c7eb7d9f`, and the pin moved to the merge commit the same day (PLAN.md section 8, sync to `2cdc7ceb`).
Recaptured at `2cdc7ceb`, every Moc of the probe is the one captured at `380ff80f`; the capture changed in its header and in the `geo-c` row alone, which now reports AST__NOCNV in place of the crash.

## The question

Pull request 124 rewrites the search `astAddRegion` makes for the HEALPix cells of a Region: it marks the cells the Region's boundary mesh passes through at every order, subdivides only those, and tests one cell center everywhere else.
Its claim is that the result is the exact center rule at any MinOrder, the cells whose centers the Region contains, so that MinOrder affects only the time taken.
This report asks whether the library at the head of the pull request gives the center rule for every sky document of the STC-S corpus at MaxOrder 8, 10 and 12 with MinOrder left at its default, and records how long it takes against master.

## The method

### The probe

`tools/oracle_fixtures/stcs_moc_probe.c`, built against the pull request's head, reads each `stcs=yes` document of the corpus (`crates/starlink-ast/tests/fixtures/stcs/corpus.txt`, 54 documents, 48 of them `stcs=yes`) through an StcsChan with `StcsArea` set.
For each of the 25 documents that read to a Region `astAddRegion` makes a Moc of, it builds a Moc at MaxOrder 8, 10 and 12 with the default MinOrder and records the string MOC, MocLength and the MinOrder reported (`crates/starlink-ast/tests/stcs_moc_oracle/cases.rs`, 75 `CASES` rows).
It also builds each Moc with MinOrder equal to MaxOrder at orders 8 and 10 and records the XOR length of the two Mocs (50 `XORS` rows); the timing run does the same at order 12.
A document `astAddRegion` makes no Moc of is recorded with the error C reports (9 `NO_MOC` rows), so that no document leaves the comparison unnoticed.
The probe builds each document's Mocs in a forked child, because one document crashes the library (Finding 1), and records the crash as a `NO_MOC` row carrying the signal.

`crates/starlink-ast/tests/test_stcs_moc_oracle.rs` reads each string MOC back through the port's `MocChan` and compares it cell for cell, with no tolerance, to two independent oracles.

### The center-rule oracle, by order

The oracle is a predicate for each STC-S shape, written from AST's definitions with its own vector arithmetic, applied to cell centers computed by cdshealpix.
At order 8 it tests all 786,432 cell centers on the sky.
At orders 10 and 12 that enumeration is out of reach (201 million centers at order 12), so the oracle starts from the bracket the moc crate gives: every cell the moc crate says is wholly inside is taken, and the predicate decides each remaining cell of the overlap set by its center.
The test checks the bracket form against the every-center form at order 8 for every document both cover.

The Ellipse predicate needed one correction during the work, recorded here because it is a statement about what AST's Ellipse is.
The corpus document `ellipse` is the single line

```
Ellipse ICRS 10 20 4 2 30
```

At MaxOrder 12 the C Moc held 122,628 cells and the first version of the band oracle 122,617.
The 11 cells only C held, at order 12 with their centers in degrees, were:

| cell | longitude | latitude |
|---|---|---|
| 80976524 | 9.931641 | 16.928517 |
| 80978250 | 9.371338 | 16.607110 |
| 80990116 | 11.140137 | 18.043145 |
| 81287964 | 7.426758 | 17.045528 |
| 81296893 | 7.218018 | 18.033337 |
| 81340941 | 7.218018 | 18.111813 |
| 81364605 | 7.305908 | 18.898535 |
| 81389060 | 7.932129 | 20.612801 |
| 81570980 | 9.030762 | 22.175287 |
| 81585895 | 10.700684 | 23.409383 |
| 81586058 | 10.777588 | 23.439872 |

The oracle held no cell that C did not, and at MaxOrder 8 and 10 the two agreed exactly.

That oracle modeled the Ellipse on the plane tangent to the sphere at its center (the orthographic projection), with the sines of the semi-axes as the projected semi-axes.
At each of the 11 centers its elliptical distance exceeded 1 by between 1.8e-6 and 1.7e-4.

AST defines the Ellipse otherwise.
`ellipse.c`'s `Transform` resolves the offset of each point from the center with `astResolvePoints`, which on a SkyFrame gives the signed geodesic distance along the great circle from the center through the end of the major axis and the geodesic distance across it.
A point is inside when `(px/a)² + (py/b)² <= 1`, with the semi-axes `a` and `b` as geodesic distances, the end of the major axis being the point at distance `a` from the center along the position angle.

A C program built against the PR head `380ff80f` read the document through an StcsChan and called `astPointInRegion` on the 11 centers.
All 11 are inside, and stay inside when each coordinate is moved by 5e-7 degrees either way; the center is inside and (10, 25.5) is outside.

The oracle's Ellipse is now AST's definition, and it agrees with C's Moc of `ellipse` at MaxOrder 8, 10 and 12.
The difference was the oracle's, so it is not a finding.

### The CDS center mode

For the documents made of Circles and AllSky alone, under Not, Union, Intersection and Difference, the test also builds the set from cdshealpix's `cone_coverage_centers` (the cells whose centers a cone holds, by CDS's own arithmetic), combined with the moc crate's set operations.
This is a second oracle that shares no predicate code with the first, and it checks the first oracle's cone case in turn: the test holds it to the every-center oracle at order 8.
cdshealpix has a center mode for cones only, so the other shapes rest on the predicate oracle.

### The XOR check

For every row C's default Moc must equal its own Moc with MinOrder equal to MaxOrder: from the capture at orders 8 and 10, and from the timing run at order 12.
For the documents the band oracle cannot bracket at orders 10 and 12, this is the only test at those orders.

### What is excluded, and why

The lists below are copied from the test and from `crates/starlink-ast/tests/common/stcs_corpus.rs`.
Every list has a companion test that fails when its reason stops holding, so a list cannot outlive its cause.

`CENTER_RULE_EXCLUDED`, documents whose Moc is not the center-rule set; each row still asserts that C's Moc is empty at all three orders:

| document | reason |
|---|---|
| `allsky` | AllSky reads as a negated NullRegion, whose Moc C makes empty |
| `allsky-fillfactor` | AllSky reads as a negated NullRegion, whose Moc C makes empty |
| `union-allsky` | the Union simplifies to a negated NullRegion, whose Moc C makes empty |
| `timeinterval-allsky` | the Interval's sky axes are unbounded, and C makes its Moc empty |
| `position` | a PointList has no area; C makes its Moc empty where the overlap rule would give the containing cell |

The four AllSky rows are Starlink/ast issue 116, which predates the pull request.

`NO_BRACKET`, documents the band oracle refuses at orders 10 and 12, where the XOR check is their only test:

| document | reason |
|---|---|
| `compound-union` | a Union holding a Box; the moc crate refuses every Box (cds-moc-rust issue 19) |
| `adass2010-figure1` | a Union holding a Box; the moc crate refuses every Box (cds-moc-rust issue 19) |
| `nested-intersection-difference` | an Intersection holding a Difference with a Box; the moc crate refuses every Box (cds-moc-rust issue 19) |

`EMPTY_AT_ORDER`, rows compared although both sides are empty, so that the comparison compares nothing:

| document | orders | reason |
|---|---|---|
| `circle-arcsec` | 8, 10, 12 | a Circle of radius 1 arcsecond holds no cell center at that order |

`C_FINDINGS`, rows at which C disagrees with the oracle:

| document | order | finding |
|---|---|---|
| `geo-c` | 8 | Finding 1: astAddRegion dereferences a NULL FrameSet for a SkyFrame whose System is Unknown |

`CDS_CENTER_DOCUMENTS`, the documents the CDS center mode covers: `misspelt-keyword`, `stcs-ex1`, `compound-with-time`, `allsky`, `allsky-fillfactor`, `union-allsky`, `circle-arcsec`, `timeinterval-allsky`, `adass2010-figure1-nobox`, `not`, `velocity-interval`, `circle-error-range`, `circle-position-error`, `teb-timescale`, `intersection-not`, `difference`.
Four of them are in `CENTER_RULE_EXCLUDED` and are not compared.

`NOT_A_SKY_AREA`, documents that read to a Region which neither AST nor the oracle takes for an area of the sky; these are the probe's 9 `NO_MOC` rows, and the test checks that C reports `AST__NOSKY` for each (or that a finding records its crash) and that the oracle refuses each too:

| document | reason |
|---|---|
| `time-spectral` | a time interval with spectral coordinates and no space sub-phrase |
| `spectral-interval` | a spectral interval and no space sub-phrase |
| `redshift-interval` | an optical velocity interval and no space sub-phrase |
| `time-jd` | a time interval in Julian dates and no space sub-phrase |
| `geo-c` | the space sub-phrase is in the GEO_C frame, which the oracle does not model |
| `redshift-radio` | a radio redshift interval and no space sub-phrase |
| `redshift-relativistic` | a relativistic redshift interval and no space sub-phrase |
| `box-cart2-units` | a Box in the CART2 frame, which the oracle does not model as a sky frame |
| `ellipse-cart2` | an Ellipse in the CART2 frame, which the oracle does not model as a sky frame |

`NOT_A_REGION`, documents whose area does not read to a Region, so that the probe makes no Moc of them:

| document | reason |
|---|---|
| `circle-unit-m` | the reader rejects a spherical frame in meters |
| `position-interval-unit-m` | the reader rejects a spherical frame in meters |
| `convex` | the reader does not support a Convex |
| `box-cart1` | the reader rejects a space frame of one axis |
| `box-cart3` | the reader rejects a space frame of three axes |
| `box-missing-bsize` | the reader rejects a Box with one size |
| `polygon-odd-vertex` | the reader rejects a Polygon with an odd number of values |
| `ellipse-missing-angle` | the reader rejects an Ellipse with no position angle |
| `intersection-one-region` | the reader rejects an Intersection of one region |
| `time-identifier` | a time position alone; with StcsArea alone the read gives no object |
| `time-error-range` | a time position alone; with StcsArea alone the read gives no object |
| `spectral-moon` | a spectral position alone; with StcsArea alone the read gives no object |
| `redshift-error-range` | a redshift position alone; with StcsArea alone the read gives no object |
| `spectral-error-range` | a spectral position alone; with StcsArea alone the read gives no object |

The remaining 6 of the 54 corpus documents are `stcs=no` rows, which the STC-S reader rejects.

## The result

Every comparison agrees, cell for cell; the one finding is a crash, not a disagreement (Finding 1).

| order | center rule | CDS center mode | XOR, default against exhaustive |
|---|---|---|---|
| 8 | 20 | 12 | 25 |
| 10 | 17 | 12 | 25 |
| 12 | 17 | 12 | 25 |
| all | 54 | 36 | 75 |

The center-rule count is the 75 `CASES` rows less the 15 of the five `CENTER_RULE_EXCLUDED` documents and the 6 of the three `NO_BRACKET` documents at orders 10 and 12; three of the 54 are the empty `circle-arcsec` rows.
The CDS count is the 12 covered documents not in `CENTER_RULE_EXCLUDED` at three orders; three of the 36 are `circle-arcsec`.
Every XOR is 0.
At order 12, this was checked in the timing table with

```shell
awk -F'\t' '$1=="c-pr" && $4=="exhaustive" {n++; if ($7 != 0) bad++} END {print n, bad+0}' \
    docs/perf/2026-12-06-linux-x86_64-moc-boundary-descent.tsv
```

which prints `75 0` (25 documents at orders 8, 10 and 12), and the default MocLength of every `c-pr` row in the table equals the capture's.

There is one finding, and it predates the pull request.

By contrast, at the pin the default search differs from its own exhaustive search in 15 of the 25 documents at order 8, 9 at order 10 and 6 at order 12 (up to 127 cells, in `difference` at order 12), and for `stcs-ex1` at order 8 the pin's default Moc is empty where the exhaustive one holds 12 cells.

## Timing

`tools/oracle_fixtures/time_stcs_moc.sh` times the call to `astAddRegion` (or `Moc::add_region`) alone, single-threaded wall-clock seconds from a monotonic clock, in three engines: `c-pr`, the C library at the pull request's head `380ff80f`; `c-pin`, the C library at the pin `82aabf65`; and `rust`, the port's `Moc::add_region`, which still has the pin's search, so that `rust` against `c-pin` is the like-for-like pair.
Both C libraries are cmake Release builds; the port is a `--release` build.
The run was on a shared node with 118 logical CPUs (AMD EPYC 7713P) at a load average of 9 to 10 throughout, and took about 24 minutes.
The C engines build each document's Mocs in a forked child, while the port runs in one process, so the first add of a document on the C side can carry copy-on-write page faults; rows of a few milliseconds are uncertain to that extent, and the order-12 rows are the ones to quote.

The headline document `adass2010-figure1`, in seconds, with each engine's XOR length of the default Moc against its exhaustive one:

| order | setting | `c-pr` | `c-pin` | `rust` | XOR `c-pr` | XOR `c-pin` | XOR `rust` |
|---|---|---|---|---|---|---|---|
| 8 | default | 0.062 | 0.055 | 0.050 | 0 | 14 | 14 |
| 8 | exhaustive | 0.392 | 0.826 | 0.770 | | | |
| 10 | default | 0.218 | 0.219 | 0.199 | 0 | 23 | 23 |
| 10 | exhaustive | 5.75 | 12.61 | 11.73 | | | |
| 12 | default | 0.903 | 1.419 | 1.317 | 0 | 31 | 31 |
| 12 | exhaustive | 85.6 | 199.6 | 186.0 | | | |

Geometric means over the corpus (25 documents at three orders each):

| rows | `c-pr` / `c-pin` | `rust` / `c-pin` |
|---|---|---|
| 75 default | 1.33 | 0.77 |
| 75 exhaustive | 0.69 | 0.84 |
| 25 default at order 12 | 1.36 | 0.86 |
| 25 exhaustive at order 12 | 0.65 | 0.89 |

The order-12 exhaustive rows sum to 238.7 s for `c-pr`, 551.4 s for `c-pin` and 527.1 s for `rust`.
The means were computed with

```shell
awk -F'\t' '!/^#/ && $1 != "engine" {k = $2 FS $3 FS $4; s[$1, k] = $5; K[k] = 1}
  END {for (k in K) {split(k, a, FS); n[a[3]]++
         p[a[3]] += log(s["c-pr", k] / s["c-pin", k]); r[a[3]] += log(s["rust", k] / s["c-pin", k])}
       for (t in n) printf "%s %d %.3f %.3f\n", t, n[t], exp(p[t] / n[t]), exp(r[t] / n[t])}' \
    docs/perf/2026-12-06-linux-x86_64-moc-boundary-descent.tsv
```

and the order-12 rows by adding `&& $3 == 12` to its first condition.
The whole table, 150 rows per engine, is `docs/perf/2026-12-06-linux-x86_64-moc-boundary-descent.tsv`.

### Observations

Neither observation is a disagreement with the center rule, so neither is a finding.

**Default MinOrder time.**
At the default MinOrder the pull request's head is slower than the pin on most documents: the geometric mean of `c-pr` / `c-pin` over the 75 default rows is 1.33, and over the 25 order-12 default rows 1.36.
It is slower in 65 of the 75 default rows, and clearly faster only on the large documents at order 12 (`adass2010-figure1` 0.64, `compound-union` 0.65, `compound-with-time` 0.72, `adass2010-figure1-nobox` 0.73 and `polygon` 0.94), and up to 2.3 times slower on the Box documents (`two-axis-box` takes 0.035 s against 0.015 s at order 12).
Both C engines fork per document, so copy-on-write does not explain the gap.
The pin's default search is not exact: its default Mocs differ from its exhaustive ones on 15 of the 25 documents at order 8, 9 at order 10 and 6 at order 12, as the perf table's `xor` column shows.
The comparison at the default MinOrder is therefore between an exact search and an inexact one.

**The pin's exhaustive search missed a cell.**
The exhaustive Mocs of `compound-with-time` differ by one cell between the two C libraries at orders 10 and 12 (6,926 against 6,925 and 27,621 against 27,620).
The pull request's head's Moc equals the center rule, so the pin's exhaustive search (MinOrder equal to MaxOrder, with the old nine-point classification) missed that cell.
This is consistent with the pull request's claim that the old search could miss cells even when exhaustive, and it is not a finding against the pull request.

## Findings

### Finding 1: astAddRegion dereferences a NULL FrameSet for a SkyFrame whose System is Unknown

Fixed upstream in `c7eb7d9f`, merged in `2cdc7ceb`: `astAddRegion` and `astAddPixelMask<X>` report AST__NOCNV when no Mapping to ICRS can be found.
At the pin the probe's `NO_MOC` row for `geo-c` carries that status and `C_FINDINGS` in `test_stcs_moc_oracle.rs` is empty.

The corpus document `geo-c` is the single line

```
Circle GEO_C 10 20 1
```

which an StcsChan with `StcsArea` set reads, with a warning, to a Circle on a SkyFrame whose `System` is `Unknown`.
Adding it to a Moc with `astAddRegion` crashes the process with a segmentation fault in `astGetMapping_`, called from `AddRegion`.
It crashes at the PR head `380ff80f` and at the pin `82aabf65`, so it predates PR 124; the timing run's C engines both recorded the crash at MaxOrder 8.

In `moc.c`, `AddRegion` calls `astConvert( picked_frame, fs, "" )` (line 2802 at `380ff80f`, line 2739 at `82aabf65`) to get the FrameSet from the Region's Frame to the HPX12 grid.
There is no conversion from a SkyFrame of unknown system, so `astConvert` returns NULL without setting the status, and the next line passes that NULL to `astGetMapping` without checking it.
`AddPixelMask<X>` has the same pattern (line 2303 at `380ff80f`, line 2254 at `82aabf65`), where the result of `astConvert( picked, fs, "" )` goes to `astGetMapping` unchecked.

A reproducer, with `source` delivering the text above line by line as `ast_tester/check_stcs_corpus.c` does:

```c
AstStcsChan *ch = astStcsChan( source, NULL, "StcsArea=1" );
AstRegion *region = (AstRegion *) astRead( ch );
AstMoc *moc = astMoc( " " );
astSetI( moc, "MaxOrder", 8 );
astAddRegion( moc, AST__OR, region );   /* segmentation fault */
```

The expected behavior is an error status, as a Region without a pair of celestial axes gets (`AST__NOSKY`, "The supplied Box does not contain a pair of celestial coordinate axes."), so that the caller can clear it and go on.
`tools/oracle_fixtures/stcs_moc_probe.c` records this crash in `NO_MOC` as `("geo-c", -11, "signal 11 (Segmentation fault) in astAddRegion at MaxOrder 8")`, so the row changes when C is fixed.

## Stage 2

The user has decided the sequence: Finding 1 is fixed in the pull request first, the pull request merges before this branch does, and the port follows the head that fixes it.
Stage 2 ports the pull request's `AddRegion`, `PutBox` and `PutCell` and its seven new functions into the port's `Moc::add_region`, function for function, with the old nine-point path kept for pixel masks.
The port is then held bit for bit to this capture's cells (the default MinOrder at orders 8, 10 and 12, and MinOrder equal to MaxOrder at order 8), and `region_moc_add_oracle` is regenerated from the pull request's head, naming the cases whose cells change.
The sixteen new `testmoc.c` checks gain Rust counterparts, and the two fifty-cell tolerances in `test_moc.rs` become exact equality, as in C.
The port's target is to be within ten percent of C at the default MinOrder, measured on `adass2010-figure1` at orders 8, 10 and 12 with a Release C build and a `--release` Rust build on the same machine; the exhaustive times are recorded beside them but not held to the target, and the report gains the port's times when stage 2 lands.
Stage 2 also extends the center-rule check in `test_stcschan_corpus.rs` to the default MinOrder.
After the merge, the `AST_HEAD` value in the `env` column of the `stcs_moc_probe` row (and of the regenerated `region_moc_add_probe` row) is changed to the new pin before the recapture, since `cases::HEAD` prints whatever it says.
Done on 2026-12-06: the `stcs_moc_probe` row names `AST_HEAD=2cdc7ceb` and has no `known` label; `region_moc_add_probe` was not regenerated, since its capture is the same at both pins, so its row did not change.

## The head validated

The C library validated is Starlink/ast `380ff80f` (`cases::HEAD` in `crates/starlink-ast/tests/stcs_moc_oracle/cases.rs`), the head of pull request 124 on 2026-12-06, against the pin `82aabf65`.
The pin moved to the merge commit `2cdc7ceb` on 2026-12-06 and the capture was recaptured there; `cases::HEAD` now reads `2cdc7ceb`.

## Stage 2 timing

The port's `Moc::add_region` has the boundary descent since `da1706a4`, and `tools/oracle_fixtures/time_stcs_moc.sh - docs/perf/2026-12-07-linux-x86_64-moc-boundary-descent-port.tsv 12` timed it at that commit against the C library at the pin `2cdc7ceb`, which is the merged pull request, so that `rust` against `c-pin` is now the like-for-like pair.
The `-` leaves out the `c-pr` engine, as the pull request has merged.
The C library is a cmake Release build and the port a `--release` build, on the machine of the stage 1 run (a shared node, 118 logical CPUs, AMD EPYC 7713P), at a load average of 9.4 to 10.2 throughout; the run took about 9 minutes.

The headline document `adass2010-figure1`, in seconds:

| order | setting | `c-pin` | `rust` | `rust` / `c-pin` | MocLength | XOR `c-pin` | XOR `rust` |
|---|---|---|---|---|---|---|---|
| 8 | default | 0.0624 | 0.0584 | 0.94 | 2259 | | |
| 8 | exhaustive | 0.402 | 0.353 | 0.88 | 2259 | 0 | 0 |
| 10 | default | 0.223 | 0.206 | 0.93 | 9336 | | |
| 10 | exhaustive | 5.90 | 5.14 | 0.87 | 9336 | 0 | 0 |
| 12 | default | 0.914 | 0.892 | 0.98 | 37009 | | |
| 12 | exhaustive | 88.1 | 81.0 | 0.92 | 37009 | 0 | 0 |

The XOR length of the default Moc against the exhaustive one is 0 in all 150 rows of each engine, and the two engines give the same MocLength in every row, so the port's exhaustive check at orders 10 and 12, which the test suite cannot afford, agrees with C's.

Geometric means of `rust` / `c-pin` over the corpus (25 documents), computed with the awk of the section Timing with the `c-pr` term dropped:

| rows | `rust` / `c-pin` |
|---|---|
| 75 default | 0.75 |
| 75 exhaustive | 0.79 |
| 25 default at order 12 | 0.83 |
| 25 exhaustive at order 12 | 0.82 |

The order-12 exhaustive rows sum to 245.4 s for `c-pin` and 229.3 s for `rust`.
The target, the port within ten percent of C at the default MinOrder on `adass2010-figure1`, holds at each of orders 8, 10 and 12: the port takes 0.94, 0.93 and 0.98 of C's time.

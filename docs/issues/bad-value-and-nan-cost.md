# Discussion: what AST__BAD, NaN and infinity cost in transforms

Status: the edge-only NaN path stays, with one kernel per Mapping (see "Decision"); options C and D remain open discussion.
It records what C and the port do with `AST__BAD`, NaN and infinity in transforms, what that costs, and the options for changing it, here and upstream.
Measurements are from macOS aarch64 (Apple M1 Ultra), `ast-bench` at commit `97c2d73e`, release builds, C at `-O3 -ffp-contract=off`.

## What C does

- Every `Transform` kernel tests each input for `AST__BAD` and writes `AST__BAD` for it; nothing else is treated as bad.
  A NaN or infinite input goes through the arithmetic and comes out as IEEE makes it (`matrixmap.c` `Transform`, diagonal branch: one compare, one multiply, one select per value).
- `astTransform` (`mapping.c:24815`) calls `astReplaceNaN` on the result.
  That does nothing unless the environment variable `AST_REPLACE_NAN` is set (`pointset.c:1614`); with it set to 1 it replaces NaN outputs with `AST__BAD`, and with another value it reports an error.
- A CmpMap transforms each component through `astTransform` (`cmpmap.c:4110`), so with `AST_REPLACE_NAN` set the replacement runs after every stage, not once at the edge.
  By default it never runs, and C's outputs can hold NaN and infinity.

## What the port does

- The output contract (`CLAUDE.md`) is that outputs always use `BAD_VALUE`, never NaN; NaN is accepted on input as bad.
- Kernels test each input with `is_bad`, which is true for `BAD_VALUE`, NaN and both infinities (`mappings/helpers/mod.rs`).
  So in a CmpMap every stage re-tests every value, where C tests only for `AST__BAD`.
- The handling of infinity is not uniform: UnitMap and NormMap turn only NaN into `BAD_VALUE` and pass infinity through (`unit.rs:88`, `normmap.rs:164`), unlike the kernels that use `is_bad`.
- There is a second path, `transform_nan_protocol` (`mappings/mod.rs:978`): it copies the input with `BAD_VALUE` turned into NaN, runs each stage's `transform_into_nan`, which lets NaN propagate without per-value tests, and turns NaN back into `BAD_VALUE` in one pass over the output.
  It is the "convert once at the edge" design, but only `ast-bench` and tests call it; `Mapping::transform` and the C API use the per-stage path.

## What it costs

### The per-value test in a cheap kernel

The Roman benchmark's 2x2 diagonal MatrixMap (`ast-bench roman`), while the data fits in cache:

| Bad-value test | Million points per second |
|---|---:|
| C: `v == AST__BAD` | 3 700 |
| Port with C's test (experiment, not kept) | 3 600 to 3 800 |
| Port with `is_bad` (current) | 2 000 |
| Port, four exact rewrites (blocked checks, two comparisons) | 1 750 to 2 300 |

C's compiled loop and the port's with C's test are the same instructions (`fcmeq`, `fmul`, `bsl` per pair of values); `is_bad` adds three vector operations per pair to a loop that is otherwise a multiply.
At the full Roman array (4088 x 4088 points) memory bandwidth dominates and the port is at 0.9 of C.
`matrix_diagonal_long_array_with_non_finite_inputs` in `tests/test_matrixmap.rs` pins the port's stricter behavior.

### The per-value test in real chains

Nanoseconds per point at 1 000 000 points, per-stage path against the edge-only NaN path:

| Case | Per-stage | NaN path | C |
|---|---:|---:|---:|
| `lsst.ast` forward | 149.7 | 150.8 | 210.9 |
| `lsst2.ast` inverse | 1443 | 1446 | 1724 |
| ACSIS cube forward | 57.9 | 59.7 | 61.1 |
| `rigby.map` forward | 122.3 | 116.1 | 133.9 |
| `brad.map` inverse | 16.2 | 18.5 | 14.7 |
| UnitMap 2-D | 0.51 | 1.74 | 0.32 |
| WinMap 2-D | 0.58 | 1.80 | 0.50 |
| ZoomMap 2-D | 0.55 | 1.85 | 0.70 |

In every chain but `rigby` the edge-only path is no faster, and for cheap Mappings it is two to three times slower.
The kernels' per-value tests are branchless selects, which cost little next to real arithmetic, so skipping them saves little; the two boundary passes cost about 1.2 ns per point for two axes, because the caller's input cannot be changed in place and has to be copied.
Converting once at the edge only pays when the stages are many and cheap.

### Keeping the edge-only path correct

All 2 313 corpus transforms give the same bits on the two paths, and `ast-bench bits` fails on any that do not.
Four did not until `21f29412`: a Mapping with no NaN path of its own wrote `AST__BAD` into the pipeline, where a later stage scaled it as a number (`cap_xphmap_01.map`, `cap_xphmap_02.map` and its `.simp`, `neg_switchmap_series_lower.map`).
That is the general risk: wherever `AST__BAD` means more than "a value that poisons arithmetic", NaN propagation is not the same rule, and each such place needs its own handling on the NaN path.
Known places:

- MatrixMap: a zero element masks a bad input (`0 * NaN` is NaN);
- PolyMap: C skips a zero power, so a bad input with power zero does not poison the term;
- SwitchMap and SelectorMap: a bad selector selects no route;
- LutMap: a bad table entry, and the flags marking entries next to one;
- Regions: `AST__BAD` marks a point outside;
- every kernel that writes `AST__BAD` for a point outside its domain (projections, iterative inverses that fail to converge).

## Audit of the `transform_into_nan` overrides

Twenty-three Mapping classes override `transform_into_nan`; every other class inherits the default, which runs `transform_into` and turns the `BAD_VALUE` it writes into NaN.
Read at commit `3b17b0ae`, the overrides fall into four groups.

**Copies of the default (8).**
DssMap, LutMap, MathMap, RateMap, SpecMap, SplineMap, TimeMap and UnitNormMap override the method with the default's body, word for word.
They gain nothing from the protocol and would behave the same with the override deleted.

**Routing only (2).**
CmpMap and TranMap pass the call to their components' `transform_into_nan`.
CmpMap's series path shares `series_batches` with `transform_into`, through a flag; its parallel path and TranMap's repeat the few lines that choose a component and direction.

**One kernel, the bad value passed in (4).**
These share their arithmetic with `transform_into` and differ only in the value written for a bad point.

- ChebyMap and PolyMap call `poly_transform` with `BAD_VALUE` or NaN.
  Their iterative inverse has no NaN form: the NaN path copies the input with NaN turned into `BAD_VALUE`, runs the same Newton-Raphson inverse, and turns `BAD_VALUE` back into NaN.
  PolyMap's 2-D SIMD evaluators, under the `simd-eval` feature, are two functions around one kernel that differ only in the passes before and after it.
- WcsMap calls `project_in_place` with `BAD_VALUE` or NaN.
- SphMap shares PAL's slice conversions and `pole`, but repeats the surrounding loop without its bad-value test.
  Its inverse counts every point as an `astPalDcs2c` call where `transform_into` leaves out the bad ones; `call_count_parity` times only `transform_into`, so nothing notices.

**Repeated arithmetic (9).**
ZoomMap, ShiftMap, UnitMap, WinMap, PermMap, MatrixMap, NormMap, GrismMap and PcdMap write the kernel a second time without the per-value test.
For PermMap and MatrixMap the second copy does not call the kernel `transform_into` calls (`apply_perm`, `apply_matrix`); for the others the formula is the same text twice.
This is the defect the decision has to remove whichever way it goes: two copies of a formula can drift apart, and `ast-bench bits` notices only where the corpus has a case that takes them apart.

## Decision

Decided 2026-12-18: the NaN path stays, as the entry for callers whose data uses NaN for a bad value, and every Mapping writes its kernel once.

### What the timing showed

The JavaScript binding (`docs/superpowers/specs/2026-12-08-javascript-api-design.md`, section 9, item 7) needs NaN in both directions.
The rule set in advance was that `transform_into_nan` stays if the NaN path is at least 10% faster than `transform_into` on at least one shape a viewer uses and slower on none.
A viewer transforms one point under the cursor, a few thousand for a grid, and chains read from FITS headers; 1 000 000 points stand for a survey.

Measured on macOS aarch64 (Apple M1 Ultra) at commit `3b17b0ae`, release build, three rounds each.
`ast-bench run --nan --npoints 1,4096,1000000` timed the bench set and eight FITS headers (`docs/perf/2026-12-17-nan-protocol-headers.txt`: TAN, SIN, TAN-SIP, TNX, ZPN, HPX, a SIP cube and an optical-velocity spectrum), and `ast-bench sweep --nan` timed the whole corpus at 100 and 100 000 points.
Every row is in `docs/perf/2026-12-17-macos-aarch64-nan-protocol.tsv`.
The figures below are the NaN path's time divided by `transform_into`'s, the geometric mean over the cases with the best case beside it:

| Set | Points | Cases | NaN / per-stage | Best | At least 10% faster | Slower |
|---|---:|---:|---:|---:|---:|---:|
| bench | 1 | 95 | 1.20 | 0.90 | 1 | 85 |
| bench | 4 096 | 95 | 1.40 | 0.93 | 0 | 88 |
| bench | 1 000 000 | 95 | 1.41 | 0.96 | 0 | 87 |
| FITS headers | 1 | 16 | 1.02 | 1.00 | 0 | 16 |
| FITS headers | 4 096 | 16 | 1.24 | 0.99 | 0 | 15 |
| FITS headers | 1 000 000 | 16 | 1.29 | 1.00 | 0 | 16 |
| corpus sweep | 100 | 2 463 | 1.34 | 0.73 | 14 | 2 312 |
| corpus sweep | 100 000 | 2 565 | 1.61 | 0.90 | 2 | 2 452 |

By the rule the NaN path would go, but the rule measured something other than the binding's use.
The NaN timing includes two passes over all the data, a copy of the input with `BAD_VALUE` made NaN and a sweep of the output with NaN made `BAD_VALUE`, while `transform_into` is timed bare.
The passes cost about 1.3 ns per point for two axes, and show as a near-constant addition on every cheap Mapping: at 4 096 points UnitMap goes from 0.24 to 1.58 ns per point, ZoomMap from 0.49 to 1.54, and the TAN projection's inverse from 7.6 to 9.4.
A caller whose data already uses NaN makes neither pass on the NaN path, and makes one, `BAD_VALUE` to NaN on the output, on the other.

Set the passes aside and the timings say the two paths cost about the same.
The per-value tests are branchless selects, which cost about 0.2 ns per point on the cheapest kernel and nothing measurable next to a projection or a sky conversion.
On long chains the NaN path is faster even after paying both passes: `lsst.map` forward goes from 81.9 to 79.4 ns per point and `rigby.map` from 112 to 107.
The decision rests on what callers outside the Starlink software expect, a bad value given as NaN rather than a -1.8e308 to test for, and the timings show the NaN path costs them nothing.
`ast-bench bits --base main` matched at the same commit.

Timed again on 2026-12-18 with each kernel written once (next section), the same `run` timings give the same geometric means to two places on both sets at every count (`docs/perf/2026-12-18-macos-aarch64-nan-protocol-one-kernel.tsv`).
The long chains' edge has gone: at 4 096 points `lsst.map` forward takes 83.7 ns per point per stage and 85.4 on the NaN path, `rigby.map` 119.0 and 118.9, and no case is now more than 2% faster on the NaN path.
`rigby.map`, which holds a SlaMap, is also 7% slower per stage than the day before, in line with the code-layout slowdown `ast-bench compare` showed for SlaMap after that change.
These figures still include the two passes, which a caller whose data already uses NaN does not make.

### A FrameSet carries NaN through its chain

The timings above went through `transform_nan_protocol`, whose two passes hid what the NaN path saves a caller whose data already uses NaN, such as the JavaScript package.
They also hid that a FrameSet inherited the default: its whole chain ran per stage, and one pass over the output made each `BAD_VALUE` NaN.
FrameSet now passes the call to the Mapping between its Frames, as CmpMap and TranMap pass it to their components.

Measured on 2026-12-23 on the same machine, forward, 1 000 000 points, best of eight or nine alternating rounds, the outputs the same bits in the JavaScript runs:

| FrameSet | Library before, ns per point | After | npm package before, ms | After |
|---|---:|---:|---:|---:|
| `pixel-shear.head` | 3.1 | 1.4 | 8.3 | 4.5 |
| `tan-cdmatrix.head` | 57.2 | 52.1 | 88.2 | 78.0 |
| `dss.ast` | 81.7 | 77.6 | 115.6 | 108.1 |
| `lsst.ast` | 85.2 | 80.8 | 142.0 | 133.3 |
| `timj.ast` | 99.4 | 95.7 | | |

The pass over the output is about 0.8 ns per point of the library's figures; the rest is the difference between the stages' two kernels.
A stage with no kernel of its own made its checks and one pass over its own output inside the chain; every class has since been given one (`nan-native-mappings.md`).

### One kernel per Mapping

The audit above found the NaN path's arithmetic written a second time in nine classes, and two copies of a formula can drift apart where no corpus case takes them apart.
Now a Mapping that overrides `transform_into_nan` writes its kernel once, generic over a bad-value rule, and its two entries are one-line calls into it:

- `Checked`, behind `transform_into`, tests each input value and writes `BAD_VALUE` for a bad point;
- `Propagate`, behind `transform_into_nan`, tests nothing: a bad input is NaN, which the arithmetic carries to the output, and a point the kernel rejects is written as NaN.

The compiler builds the kernel once for each rule, so the NaN copy has no tests at all and is the same text as the other.
Each kernel keeps its own test of what a bad input is (UnitMap and NormMap test only NaN), and a test that decides more than whether the arithmetic is poisoned runs under both rules: a bad coefficient blanking an axis, a zero matrix element masking its input, an argument out of an inverse's range, a SphMap point with only some coordinates bad.
The nine repeated kernels, the four that passed the bad value in at run time and the routing of CmpMap, TranMap and FrameSet take this form, and the eight copies of the default are gone, those classes inheriting it.
The NaN entry now makes `transform_into`'s argument checks in every class, where several transformed regardless or panicked.
Those checks (`validate_transform_into`) are inlined by force: with two kernels in a class the compiler otherwise calls them, which made a single-point `transform_into` of PcdMap or TranMap 1 to 2 ns slower and left the loop over points as it was.
SphMap tests each point for a bad coordinate under both rules, since PAL's arithmetic does not carry a bad z into the longitude, nor a bad longitude into z; its NaN kernel had given such a point a finite longitude.

Six tests hold this.
`test_nan_kernels` checks the source: every override of `transform_into_nan` in the crate is one call of a kernel under `Propagate` and nothing else, the `transform_into` beside it is the same call under `Checked`, and the kernel checks its arguments with `validate_transform_into`.
`the_nan_entry_makes_the_same_checks` and `the_nan_entry_refuses_an_undefined_direction` hold the argument checks, through one Mapping of each class with a kernel of its own.
`ast-bench`'s `every_corpus_transform_agrees_on_the_two_paths`, which CI runs, requires the two entries to give the same bits over the whole corpus, so what `ast-bench bits` checked by hand is now a gate.
`a_point_with_one_coordinate_bad_gives_the_same_bits_on_both_entries` does the same for points with one coordinate bad, which the corpus does not hold, through each class with more than one input.
`a_class_that_transforms_through_a_mapping_passes_the_nan_call_to_it` tells the routing of a FrameSet and a CmpFrame from the inherited default, whose results are the same, by a NaN with bits of its own, which only a chain that carries NaN hands back.

The two points left open then are settled.
The documentation recommends the NaN entry for data that never holds `BAD_VALUE`, which it converts nowhere and transforms no more slowly (`nan-native-mappings.md`).
An input of exactly `BAD_VALUE` given straight to it is a number, and is not recognized as bad.

Infinity is not settled by this.
C takes an infinity as a number, testing only for `AST__BAD`, and the port does not treat it one way: `is_bad` takes it as bad, some kernels pass it through, and the two passes of `transform_nan_protocol` take any value that is not finite as bad.
So the two entries can disagree on it: a ZoomMap of 1e300 followed by a UnitMap takes (1e10, 5e-301) to (inf, 0.5) through `transform`, as C does, and to (`BAD_VALUE`, 0.5) through `transform_nan_protocol`.
The tests that the two entries agree use finite values, so they do not see this.
Taking an infinity as a number in `is_bad` and in the protocol's passes, as C does, makes the two entries agree on it.

## Options

### A. Keep the port as it is

Outputs never hold NaN; every kernel tests NaN and infinity as bad.
Cost: the cheapest kernels run at about half C's speed while their data is in cache (about 0.5 ns per point against C's 0.27, so about 0.2 ns per point); real chains are unaffected or faster than C.
No work.

### B. Make the edge-only path the default

Keeps the output contract, and tests each value once instead of once per stage.
The measurements above say it gains nothing on real chains and loses on cheap ones, and the list above would need auditing first.
Not worth doing as it stands.

### C. Follow C: test only `BAD_VALUE`, let NaN and infinity through

Kernels test only for `BAD_VALUE`, as C's do, and outputs can hold NaN and infinity, as C's do by default.
`BAD_VALUE` handling stays exactly C's, so bit parity with C extends to NaN and infinite inputs, which today it does not cover.
Provide helpers for callers who want one sentinel: NaN to `BAD_VALUE` over an output, and `BAD_VALUE` to NaN, which some callers do anyway since tools outside AST and Starlink have no double-precision bad constant.
Cost: an API change in the contract (`CLAUDE.md`, the design spec), the UnitMap and NormMap special cases removed, and every test that expects NaN in to give `BAD_VALUE` out revisited.
Gain: the cheap kernels' 2x while in cache, and a contract that matches the library being replaced.

### D. Propose an IEEE transform mode to upstream AST

A caller declares, for a transform call or a Mapping, that it uses no `AST__BAD`: bad values are NaN on input, NaN and infinity follow IEEE rules through every Mapping, and outputs are left as they are.
Kernels in that mode have no per-value tests at all, which is what lets compilers vectorize them (the SIMD kernels in [Starlink/ast pull request 51](https://github.com/Starlink/ast/pull/51) already need a scalar fix-up pass for bad values), and the input copy and output sweep of option B disappear because nothing is converted.
What it needs, in C and here alike: every place listed under "Keeping the edge-only path correct" given a NaN rule (a zero matrix element masking NaN, a NaN selector selecting no route, out-of-domain points written as NaN rather than `AST__BAD`), and a test corpus run in both modes.
This is a design discussion for upstream first; the port would follow the API C adopts.

## Open questions

- Should the port's contract follow C's default (option C) before anything else, so that results for NaN and infinite inputs are comparable with C at all?
- Is there appetite upstream for option D, and would it be per call (a flag on `astTranP` and friends) or per Mapping (an attribute)?
- Do any users depend on the port turning NaN outputs into `BAD_VALUE`, or on C's `AST_REPLACE_NAN`?

# Discussion: what AST__BAD, NaN and infinity cost in transforms

Status: the edge-only NaN path is to be removed (see "Decision"), awaiting confirmation; options C and D remain open discussion.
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

The JavaScript binding (`docs/superpowers/specs/2026-12-08-javascript-api-design.md`, section 9, item 7) needs NaN in both directions, and either path can give it that.
The rule set in advance was that `transform_into_nan` stays if the NaN path is at least 10% faster than `transform_into` on at least one shape a viewer uses and slower on none; otherwise it goes.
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

The NaN path is slower on every shape, so by the rule it goes.
The single bench case at the bar is `lsst.map` forward at one point (0.90); the sweep cases past it are deep nests of cheap Mappings at 100 points, led by `cap_deep_nest_zoom.map` (0.73).
The largest losses are the cheap Mappings whose NaN form repeats their arithmetic: PermMap 3.6 to 8.8 times slower, UnitMap 3.6 to 6.8, and the optical-velocity spectrum 3.5 to 4.5 from 4 096 points up.
`ast-bench bits --base main` matched at the same commit, so the timings compare two paths that give the same bits.

The comparison leans against the NaN path by one pass over the data.
Its timing includes both boundary passes (`BAD_VALUE` to NaN on a copy of the input, NaN to `BAD_VALUE` on the output), while `transform_into` is timed bare; a binding that hands NaN to JavaScript pays one pass on either path, NaN to `BAD_VALUE` on the way in or `BAD_VALUE` to NaN on the way out.
One pass costs about 0.6 ns per point for two axes.
On the chains where the NaN path comes closest, which take 100 ns per point and more, that is under 1%; on the cheap Mappings, where it would matter, the NaN path is two to nine times slower, far more than one pass explains.
Crediting it changes no shape's outcome.

Carrying the decision out removes `Mapping::transform_into_nan`, its 23 overrides, `transform_nan_protocol`, and `ast-bench`'s `rust-nan` engine and `--nan` option.
The nine repeated kernels of the audit go with it, and so does SphMap's inverse call count, so `transform_into` is the one kernel of every Mapping.
The binding then makes one pass over each output, `BAD_VALUE` to NaN, and takes NaN on input as `transform_into` already does.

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

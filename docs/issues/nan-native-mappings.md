# Plan: a NaN path with no conversion between stages

Status: agreed 2026-12-23; every step of the order of work is done, and since 2026-12-25 nothing in the crate converts on the NaN path (see "Nothing converts, and the NaN path is never the slower one").
It follows the JavaScript API work and does not block it.
See also `bad-value-and-nan-cost.md`, which records why `Mapping::transform_into_nan` exists and which classes have a kernel for it.
Measurements are from macOS aarch64 (Apple M1 Ultra), release builds, 4 096 points unless stated, on 2026-12-23.

## The problem

Before this work, twenty-seven Mapping classes inherited the default `transform_into_nan`, which runs `transform_into`, which writes `BAD_VALUE`, and then makes a pass over the output to turn that into NaN.
None does now.
The cost is per stage, not per chain.
A chain with a TimeMap in the middle and another later makes the pass twice, even when every other stage carries NaN.

For some classes the default's pass is one of several.
A TimeMap on the NaN path copies its input testing each value, tests each value again at every conversion step, makes a pass that turns NaN into `BAD_VALUE`, and then the default's pass turns it back.
SlaMap and SpecMap do the same but for the test in the copy.

Of the 1 301 Mappings in the transform corpus, 476 hold at least one such stage and 172 hold two or more.
Most of those are regression fixtures.
Of the 289 FrameSets under `wcsconv/inputs` and `wcsconv/framesets`, which come mostly from FITS headers, 256 hold none and the other 33 hold one each: a SpecMap in 24, a MathMap in 6, a SlaMap in 2 and a SplineMap in 1.

## What it costs

The extra time is the default NaN path less `transform_into`, over the corpus cases whose only such stages are of that class.

| Class | Cases | `transform_into`, ns per point | Extra on the NaN path | Share |
|---|---:|---:|---:|---:|
| Regions (all but NullRegion) | 192 | 13.8 | 1.05 | 8% |
| SpecMap | 142 | 3.7 | 0.32 | 8% |
| SlaMap | 112 | 85.5 | 0.79 | 1% |
| MathMap | 108 | 9.8 | 0.78 | 8% |
| TimeMap | 72 | 1.7 | 0.39 | 18% |
| UnitNormMap | 56 | 3.2 | 0.88 | 26% |
| LutMap | 28 | 6.0 | 0.39 | 8% |
| SwitchMap | 28 | 7.5 | 0.18 | 5% |
| NullRegion | 22 | 0.2 | 0.79 | 80% |
| IntraMap | 20 | 10.2 | 0.72 | 7% |
| XphMap | 18 | 13.6 | 0.65 | 7% |
| DssMap | 14 | 51.4 | 0.78 | 2% |
| SplineMap | 14 | 361 | 0.90 | 0.3% |
| RateMap | 11 | 8.5 | 0.32 | 5% |

The pass is about 0.39 ns per value, so 0.8 ms for a million positions on the sky.
It matters for cheap one-axis chains and hardly at all beside a projection or a sky conversion.

## Three different things are called scanning

They have different answers, so the options below treat them apart.

1. **A conversion pass**: a loop over an array that does nothing but swap `BAD_VALUE` and NaN.
   Every one between stages can go.
2. **A test that guards arithmetic**: `if bad { bad } else { f(x) }`.
   With NaN it is redundant wherever the arithmetic carries NaN to every output.
3. **A test that decides something**: a table lookup, a cell search, a Region's inside or outside.
   A comparison with NaN is false, so without the test the kernel picks some entry and returns a number.
   It has to stay, but the kernel can write NaN itself.

## Does the arithmetic carry NaN?

This was tested, not assumed, because PAL's spherical routines do not always carry it (SphMap keeps its test for that reason).
Every conversion of SlaMap, TimeMap and one-axis SpecMap was run in both directions with its tests removed, giving each coordinate in turn NaN and infinity, and compared with today's results.

**All of them carry NaN correctly except SlaMap's `R2H` and `H2R`**, which subtract the longitude from an angle and copy the latitude through, so a point bad in one coordinate stays good in the other.
Those two need a test of both coordinates.

## Tests are cheap, and in expensive steps they pay

Prototype kernels for the three classes, median over all conversions, nanoseconds per point:

| | Saved by removing the passes | Saved by also removing the tests |
|---|---:|---:|
| SlaMap | 1.28 | 0.05 |
| SpecMap | 0.91 | 0.04 |
| TimeMap | 0.61 | 0.48 |

The passes are what is worth removing.
Removing the tests gains only in TimeMap's additions, where the branch stops the loop being vectorized: `MJDTOJD` goes from 1.36 now to 0.49 without passes and 0.20 without tests.

With 30% of the points bad, as in the corners of an all-sky map, removing the tests makes an expensive step slower, because the test is what skips the arithmetic.
The median SlaMap conversion goes from 27 ns per point now to 36 without tests, and `TTTOTDB`, at 3.4 microseconds for a good point, takes a quarter longer.
So a step costing more than a few nanoseconds should keep its test.

## Options

### A. Leave it

The cost is the first table's.
It is small where the arithmetic is large, and the JavaScript package works correctly today.

### B. Keep the tests, and write the path's own bad value

The kernel keeps its tests and its shape.
A test accepts `BAD_VALUE` or NaN on the ordinary path and only needs `is_nan` on the NaN path, and wherever the kernel wrote `BAD_VALUE` it writes `R::BAD`, which is `BAD_VALUE` on one path and NaN on the other.
This is the `BadRule` form the sixteen overriding classes use.

It works for kernels of several steps too: a value made bad at one step is that path's bad value, which the next step's test recognizes.
The last pass of SlaMap and TimeMap, which turns a NaN made by the arithmetic into `BAD_VALUE`, is then made on the ordinary path only.
The ordinary path is unchanged.

Besides the outputs:

- helpers called for each point that return a bad value as a result, such as TimeMap's `gmsta` and SpecMap's `system_change`, return the path's own;
- a helper whose value goes into further arithmetic, such as TimeMap's `ast_dat`, returns `BAD_VALUE` on both paths, since C adds it as a number;
- a bad argument that C uses in arithmetic as the number it is can give `BAD_VALUE` again by rounding, as a time added to a bad offset does, which the NaN path writes as NaN;
- stored values that can be bad and reach an output, such as a LutMap's table entries, stay `BAD_VALUE` and are translated as they are written;
- a method that returns one value to its caller, such as `Mapping::rate`, keeps returning `BAD_VALUE` and is tested where the value is used;
- `BAD_VALUE` that marks an argument as not given, such as a TimeMap's DTAI, does not change.

### C. Make NaN the only bad value inside the kernel

The copy of the input turns `BAD_VALUE` into NaN on the ordinary path, the steps know only NaN and are shared by both paths, and the ordinary path's last pass turns NaN back.
Its advantage over B is that the steps are compiled once: compiling those of SlaMap, TimeMap and SpecMap twice added about 40 KB to the WebAssembly module, with the other prototypes included.
Its disadvantage is that it changes the ordinary path, which would have to be timed and checked again.

### D. Remove the tests as well

This is B with a step's test dropped, on the NaN path, where the arithmetic carries NaN.
By the figures above it is worth doing only for the additions and scalings, chiefly TimeMap's.

### E. Carry a separate mask

A bit per point beside the coordinates would remove NaN and `BAD_VALUE` from the kernels altogether.
It changes the signature of every kernel, adds an array to every stage, and does not help a chain that already carries NaN.
Not recommended.

## Which option suits which class

| Class | Option | Why |
|---|---|---|
| TimeMap | B, and D for additions and scalings | Arithmetic carries NaN |
| SpecMap | B, and D for scalings | As TimeMap. Its last pass makes an infinite result bad, which is a decision, so it stays under both rules |
| SlaMap | B | Keep the test: it pays, and `R2H` and `H2R` need it |
| CmpFrame, Plot3D | Pass the call on | Each hands its transform to a CmpMap or a FrameSet |
| The ten Regions that share `region_transform` | B | The kernel copies a point or writes a bad one. It can also write straight into the caller's output, where it now goes through two temporary `PointSet`s |
| NullRegion | B | As the other Regions |
| LutMap, XphMap, DssMap, UnitNormMap, SplineMap forward | B | Their tests decide something |
| SwitchMap | B, calling its selector and routes through `R::transform` | Otherwise each route converts again |
| SelectorMap | B, asking each Region which points are inside | It reads a bad output of the Region's transform as the answer now |
| RateMap | B | `Mapping::rate` returns `BAD_VALUE`, tested once per value as it is stored |
| MathMap | B where the results are copied out, after a change to the C library | See below |
| IntraMap | Call the function's own NaN path | See below; the default converts for a function without one |
| SplineMap, PolyMap and ChebyMap iterative inverses | B; first converted at the edges | The iteration takes far longer than a conversion pass, but nothing in it needs `BAD_VALUE` |
| Plot | B; first left on the default | It normalizes each position and applies clipping, which cost far more than the pass, but it can write its path's own bad value as it goes |

### MathMap needed the C library changed first

The `astMathMap` documentation says that `<bad>` is the result of "any numerical error (such as division by zero or numerical overflow)", and `isbad(x)` tested for `AST__BAD`.
For finite inputs the arithmetic keeps to that by testing the operands before it operates.
Those tests look for overflow and miss some operations that are invalid on infinities:

| Expression at infinite `x` | Result before the change |
|---|---|
| `x + x` | `AST__BAD`, taken as an overflow, as it still is |
| `x - x`, `x * 0`, `x / x`, `sin(x)` | NaN, so `isbad` of it was 0 and `(x - x) == 0` was 0 rather than bad |

`mathmap.c` now takes a NaN as bad, whether it is an input or made by an expression, in the tests its operators make of their arguments, in `isbad`, and in the value it returns.
That is what the documentation said, results for finite inputs change only where `dim` overflows to an infinity, and an infinity stays a good value.

The port follows the C, on both paths.
Its evaluator takes `BAD_VALUE` or NaN as bad whichever path it runs for, and the copy of its results to the output, which it made already, writes the path's own.
It is not compiled once for each path, because an expression can give `BAD_VALUE` by arithmetic, as `-<max>` does, which a test for NaN alone would take for a number.
`tools/oracle_fixtures/mathmap_nan_probe.c` captures C's value of every function and operator for infinite, NaN and bad arguments.

### IntraMap's function can supply its own NaN path

`IntraTransform` has a provided method, `transform_nan`, beside `transform`:

- a function that implements it is trusted to take NaN as bad and to write NaN and never `BAD_VALUE`, and nothing is tested or converted;
- one that does not gets the default, which calls `transform` and turns its `BAD_VALUE`s into NaN in one pass.

`transform` is the classical path and does not change, so no existing implementation breaks, and a C function, which knows only `AST__BAD`, always goes through it.
The method's documentation states the rule, and that the two methods give the same results; a debug assertion checks that no `BAD_VALUE` comes back.

## What the prototypes gained

B was prototyped for SlaMap, TimeMap, one-axis SpecMap, the ten Regions and LutMap's forward transformation.
The results were the same bits as `transform_into`, with NaN for `BAD_VALUE`, over the whole corpus (`every_corpus_transform_agrees_on_the_two_paths`).

| Class | NaN path, median gain |
|---|---:|
| TimeMap | 39% |
| SpecMap | 21% |
| Regions | 15% |
| LutMap forward | 17% |
| SlaMap | 2% |

For whole Mappings in the npm package, 1 000 000 points under Node:

| Mapping | Now, ms | Prototype, ms |
|---|---:|---:|
| `timemap_taiutc.map` | 5.7 | 5.0 |
| `spec_run4_identity.map` (four SpecMaps) | 11.2 | 7.8 |
| `slamap_eqgal.map` | 53.3 | 49.8 |
| `rigby.map` | 147.6 | 145.9 |
| `timj.ast` | 145.3 | 142.8 |

Not measured: one-point calls, option C, the three-axis SpecMap, and the classes in the table that were not prototyped.

## A hazard to plan for

A second caller of a per-point function can stop the compiler inlining it, which slows `transform_into` as well.
The LutMap prototype did this: `transform_into` went from 1.8 to 3.7 ns per point until `forward_one` was marked `#[inline(always)]`.
The same thing slowed GrismMap through `validate_transform_into`.
Each class converted needs `ast-bench compare` on `transform_into`, not only a timing of the NaN path.

## Order of work

Each step stands on its own:

1. TimeMap, SpecMap and SlaMap by option B, with D for TimeMap's additions; CmpFrame and Plot3D pass the call on.
   This covers 26 of the 33 FITS-derived FrameSets above.
   Done.
2. The Regions by option B, writing straight into the output.
   Their test of which points are inside reads base-Frame positions that nothing else sees, so it uses the classical path under both rules, with nothing to convert.
   Done.
3. LutMap, UnitNormMap, XphMap, DssMap, SplineMap forward, NullRegion, SwitchMap, SelectorMap and RateMap by option B.
   A stored value that marks bad with `BAD_VALUE`, such as a table entry or the result of `rate`, goes through `BadRule::stored` where it is written.
   Done.
4. IntraMap gets the provided `transform_nan`.
   Done.
5. MathMap: change `mathmap.c` on the submodule branch, with a case in its test program for each expression in the table above; move the pin; port the change; then option B.
   Done.
6. The iterative inverses, which first kept a conversion at their edges, and Plot, which first kept the default, by option B.
   Done.
7. Time the two paths against each other over the corpus, and correct every kernel that is slower on the NaN path.
   Done.

## Nothing converts, and the NaN path is never the slower one

The path is for callers whose data never holds `BAD_VALUE`, such as the JavaScript package and Python code that marks a missing value with NaN.
They should be able to use it always, so it has to meet two conditions.

**No Mapping of the crate converts.**
What remains is outside its Mappings:

- an IntraMap whose function does not implement `transform_nan` knows only `BAD_VALUE`, so its output is converted;
- a Mapping defined outside the crate without a `transform_into_nan` of its own inherits the trait's, which converts;
- `transform_nan_protocol` takes and gives `BAD_VALUE`, and converts both ways.

`test_nan_kernels` holds this: no class may inherit the trait's version, and only the places it lists may call a function that converts an array.
Values that a Mapping stores with `BAD_VALUE` for bad, such as a LutMap's table entries, are still translated one at a time as they are written, as is what `Mapping::rate` and MathMap's evaluator return; the ordinary path makes the same test of the same value.

**It is never slower.**
It makes no test that the ordinary path does not, so there is no reason for it to be.
Yet when the two were first timed against each other over the whole corpus, with each path given its own bad value, it was more than 10% slower in 329 of the timings, up to 5 times.
Nearly all had half the points bad, scattered at random, so that no branch on a bad point can be predicted.
The causes were in the kernels:

- **A test for NaN that writes NaN.**
  `if v.is_nan() { R::BAD } else { v }` is needed on the ordinary path, and does nothing on the other but mispredict a branch.
  It goes behind `R::CHECKS`, or becomes a select.
- **Arithmetic on a NaN where the ordinary path skips a `BAD_VALUE`.**
  GrismMap, SphMap and the Frame geometry tested only for `BAD_VALUE` before an expensive step.
  They now test for the path's own bad value.
- **A test made late.**
  SpecMap and UnitNormMap found a bad point at the end of their arithmetic, from its result.
- **A bad point tested twice.**
  LutMap's inverse tested for one before its search and again after it, so half the points mispredicted twice.
  Interpolating a NaN gives NaN, so the second test is made only on the ordinary path.
- **Other work done for every point.**
  LutMap tested the two entries around each point for a bad one even where the table has none, which the ordinary path skipped for a bad point.
  A table without a bad entry now has no such test on either path, which makes the forward transform 30% faster on the ordinary one.
- **A NaN recognized after a `BAD_VALUE`.**
  Interval tested each coordinate for one and then the other, and then its limits, each a branch.
  It now tests an axis at a time without a branch, on both paths, and NaN needs no test since it is within no limits.
- **A branch on whether a point is inside a Region.**
  The compiler made one of the `if` that writes the value or the bad value, and a point scattered inside and outside mispredicts it on either path.
  The path that lost then depended on where the code was placed: the NaN path of an Interval took 0.91 of the time in one build and 1.23 in the next, with the same instructions.
  The value is now chosen by its bits.
- **Set-up that a single point pays for.**
  TimeMap's and SpecMap's loops, once vectorized, were all inlined in one function, and the compiler prepared the constants of every one of them before choosing the one to run.
  Each step's loop is now a function of its own.
  A UnitMap without the test for NaN is a call of `memcpy`, which takes longer than copying the one value.

`ast-bench nan-paths` makes the comparison, for one point, 100, 65 536, and 65 536 with half of them bad, and fails if the NaN path is more than 10% slower.
Run it for any change to a kernel.

Over the 10 368 timings of the corpus on 2026-12-27 (Apple M4 Max), the NaN path takes 0.98 of the ordinary path's time for one point, 0.91 for 100, 0.87 for 65 536 and 0.81 with half of those bad, and no case is reported.
One case can be: `timemap_taiutc.map`, a TimeMap between TAI and UTC, with half the points bad, was slower by about a quarter (4.2 to 5.2 ns per point) in every run of one build and in no run of another.
It still branches on each point, so where its code is placed decides it.
Its machine code on the two paths has the same branches in the same places, and one comparison fewer for each point on the NaN path, so the kernel has nothing left to remove; looking a NaN up without a branch was tried, and was slower still.

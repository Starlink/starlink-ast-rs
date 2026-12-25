# Speed-ups of the port's polynomial loops that C could take

Status: proposals for Starlink/ast, written 2026-12-25 against its `b8c42f7b`; only the first has been tried in C.

The port's PolyMap and ChebyMap use the block loop of Starlink/ast pull requests 121 and 128 and give the same bits as C.
At 65 536 points on an Apple M4 Max they are still 1.6 to 2.5 times C's speed for the forward transform (`docs/perf/2026-12-25-macos-aarch64-roman-block-powers.txt`).
These are the differences, most useful first.

## 1. Add each term in one pass over the block

`TransformLoopBlocked` (`polymap.c`) makes a pass over the block to set `term` to the coefficient, one to multiply in each power, and one to add `term` to the output.
The port adds a term that uses up to three powers in a single pass (`add_term` in `polymap.rs`), `pout[i] += c*f0[i]*f1[i]`, which does the same arithmetic in the same order without storing and reloading `term`.

Tried in a copy of the C source, with `restrict` on the pointers (nanoseconds per point at 65 536 points, best of three alternating runs, on a machine with other work running):

| Transform | C | C with one pass |
|---|---:|---:|
| `poly1_fwd` | 2.59 | 1.60 |
| `poly2_fwd` | 5.90 | 4.30 |
| `poly5_fwd` | 24.2 | 10.8 |
| `cheby3_fwd` | 8.08 | 4.60 |
| `cheby3_inv` | 94.9 | 79.4 |

`testpolymapblock` and `testchebymapblock` pass with it, so one large call still gives the bits of many small ones.

## 2. Evaluate the polynomial and its derivatives together in an iterative inverse

`IterInverse` transforms the guesses with the PolyMap and then with one PolyMap of derivatives for each input, and each `astTransform` forms the same powers again.
The port holds the polynomial and its derivatives as one polynomial with `n + n*n` outputs (`with_derivatives` in `polymap.rs` and `chebymap.rs`) and evaluates it once in each iteration.
No derivative has a power above the polynomial's own, so nothing else changes.
In the port this made the inverse of one point 30% faster for a PolyMap and 20% for a ChebyMap, and of 65 536 points 4 to 7%.
C may gain more for few points, where most of the time is the fixed cost of each `astTransform`: a two-input inverse would make one such call in each iteration in place of three.

ChebyMap's `IterSteps` can evaluate the same polynomial at its trial positions and keep the derivatives of each accepted trial.
The next iteration needs them there, so the pass that evaluates the Jacobian at every position, resolved or not, goes away.

## 3. Solve for each point with a constant number of axes

The port's per-point loop (`newton_step`, `NewtonSolver::solve`) is inlined with the number of axes a constant 1, 2 or 3, and general otherwise, so the compiler unrolls the loops over axes and the small matrix solution.
In C `astMtrSolveVec` would have to be visible to the compiler where it is called.
Its gain was not measured by itself.

## 4. NaN in place of a second evaluation for bad inputs

The port writes NaN for the powers of a bad input and turns a NaN sum into a bad value, so a point with a bad input costs what a good one does.
This does not carry over directly: C leaves a NaN that comes from good inputs, such as one infinite term less another, as NaN, where the port makes it bad.
C would have to tell the two apart, for instance by looking again only at the points whose sum is NaN.

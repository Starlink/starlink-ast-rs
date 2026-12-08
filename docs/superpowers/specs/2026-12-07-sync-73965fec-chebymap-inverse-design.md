# Sync to `73965fec`: the ChebyMap iterative inverse

Date: 2026-12-07.
Branch: `u/timj/sync-c-f1473813` (continues the previous sync; the user squashes and pushes).
Upstream range: `f1473813..73965fec`, Starlink/ast pull request 81 (`u/timj/chebymap-inverse`, 56 commits).
Upstream design: `reference/starlink-ast/docs/superpowers/specs/2026-09-10-chebymap-inverse-review-fixes-design.md`.

## Intent

The reference submodule has moved to `73965fec`.
The port follows the repository's upstream sync protocol (CLAUDE.md, "Upstream sync protocol"): every library change in the range is ported line for line, the fixture tree is re-mirrored, the oracles, probes and audits are brought to the new pin, the new and changed C tests are ported, and the sync is recorded.

## What the range changes

- `src/chebymap.c` (+1924): ChebyMap overrides the protected PolyMap hooks `IterInverse`, `GetJacobian`, `LinearGuess` and `GetNiterInverse`.
  The inverse is a bounded Newton iteration confined to the forward box (`IterInverse`, `IterSteps`, `MarkUnsolved`, `NudgeIntoDomain`, `GetIterDomain`, `OutputScale`, `SINGULAR_SLOPE`), seeded by an affine approximation at the box midpoint (`LinearGuess`, with a Chebyshev-linear fallback and a constant-midpoint PermMap fallback), with analytic first-kind-basis derivatives (`GetJacobian`, `CompareDerivTerms`).
  `AxisBounds` becomes the one way a bound is recovered from a scale and offset; `ChebyDomain` and `PolyTran` use it.
  `PolyTran` takes an n-axis box, accepts a descending one, and reports `AST__NOBOX` per axis.
  `astInitChebyMap` reports `AST__NOBOX` when coefficients exist without a box.
  `NiterInverse` defaults to 10 for a ChebyMap with a forward normalization.
  The overrides of `GetIterInverse`/`SetIterInverse` that forced the attribute off are deleted.
- `src/polymap.c` (+388) and `src/polymap.h`: the three protected hooks; `StoreArrays` frees the Jacobian and seed caches; `ReplaceTransformation(this, source, …)` samples the caller's Mapping, not the copy being refitted; a Jacobian column with no terms becomes one zero coefficient; a partly built Jacobian is discarded on error; `SetTolInverse` rejects non-finite or non-positive values and `SetNiterInverse` negative ones with `AST__ATTIN`; the loader treats an unusable `IterInv`, a negative `NiterInv` and a non-positive or non-finite `TolInv` as unset.
- `src/fitschan.c` (+11): `SIPIntWorld` skips a ChebyMap, so no SIP header is written for one.
- `src/yamlchan.c` (+118): YamlChan is not ported; deferred.
- Tests: new `testchebyinverse.c`; additions to `testchebymap.c`, `testpolymap.c`, `testpolymapinv.c`, `testfitschan.c`, `testthreads.c`, `testyamlchan.c`.
- Fixtures: `oracle/simplify_fixtures.oracle` gains inverse sections for the ChebyMap fixtures and the two new fixtures `simplify/cheby_large_offset` and `simplify/neg_polymap_unused_input`; `cap_cheby_consolidate.{map,simp}` lose an `Inv = 0` line; `transform_oracle_domains.txt` and `transform_oracle_overrides.txt` change.
- Unchanged: `wcslib/`, `pal/`, `erfa/`, `ast_err.msg`, `sun_master.tex`.

## Where the port stands

`ChebyMap` embeds a `PolyMap` and implements `Mapping` itself.
Its `build` and loader force `IterInverse` off, its transform dispatches only to the polynomial evaluator, and its dump writes the three iteration attributes as unset.
The forward normalization is held in plain `Vec<f64>` fields, so a ChebyMap always has a forward box, even with no forward coefficients (audit row CH-8, open), and the loader refuses a dump with no `FSCL` cards.
`PolyMap`'s `IterInverse` default and setter already follow the new C rule; its `set_tol_inverse` accepts any value and returns `()`; its loader errors on an unusable `IterInv`; its Jacobian builder skips a column with no terms, which yields a PolyMap with no forward transformation.
`replace_transformation` samples the copy it refits.
The SIP writer searches for a `PolyMap` by downcast, which a `ChebyMap` is not, so it already skips one.

## Goals

- Every behavior the range adds or changes in `chebymap.c`, `polymap.c` and `fitschan.c` is in the port, with C's control flow and constants.
- The simplify oracle, including the new inverse sections, passes bit for bit; every gate pin and ledger count follows the fixture tree.
- Every new or changed C test has a Rust counterpart, through the public API where it reaches, and through in-module unit tests where it tests a protected hook.
- The records (PLAN §6 and §8, the tracker, CHANGELOG, quirks, audits, c-docs ledger, guide README, probes.tsv) describe the tree at the new pin.

## Non-goals

- Porting YamlChan or XmlChan.
- Porting `testthreads.c` (C's thread-local lock machinery; not applicable).
- Changing the C-ABI shim: it has no ChebyMap entry points today, and the range changes no public C signature.
- Re-investigating the TPN round-trip inaccuracy the `tnx-cheb` override records (upstream's "out of scope").

## Anti-goals

- A tolerance, nudge size, iteration count or singularity threshold with no analogue in `chebymap.c` or `polymap.c`.
- A shared Newton skeleton with callbacks: upstream considered and rejected it, and the two loops have different stopping rules and per-point outcomes.
- Rewriting any floating-point `*_oracle/cases.rs` probe capture on Linux (captures are macOS-only).
- Loosening any gate to pass: the new oracle sections are the acceptance test for the solver.

## Constraints

- Owned values, `&mut self` mutation, `Send` not `Sync`; no locks.
  Lazily built caches use `RefCell`, as `PolyMap::lintrunc` already does.
- 1-based axes in the public API; `BAD_VALUE` on output.
- `starlink-ast` is pre-1.0: a breaking change is allowed with a CHANGELOG entry (`set_tol_inverse` becomes fallible, as upstream's `81.breaking` fragment records for C).
- The hot path (`SkyFrame` setters) is untouched; the forward ChebyMap transform must not change bits (`ast-bench bits --base main`).

## Approaches

### A. ChebyMap owns its bounded inverse, Jacobian and seed (chosen)

`ChebyMap` gets its own `iter_inverse_transform`, `jacobian` and `linear_guess`, each a line-for-line port of the C function of the same role, and its `niter_inverse` returns 10 when unset and the forward normalization exists.
`ChebyMap::transform_into`'s inverse branch dispatches to the bounded solver when `IterInverse` is in force.
A ChebyMap whose forward series has no Chebyshev normalization falls back to PolyMap's unbounded algorithm, as C's override calls its parent.
This is C's shape: the hooks are per-class vtab entries a generic driver calls, which the project's rule ("Before porting a class") says to port at the same granularity.

### B. One Newton skeleton in `PolyMap` with a `bounded` flag and callbacks

The branch's first design, which upstream's review rejected: the two loops have different stopping rules (the bounded one checks the final candidate and returns BAD on exhaustion; the unbounded one returns its last iterate), different exhaustion behavior and different `NiterInverse` needs, so the shared body fills with guards.
Rejected here for the same reasons and because it is no longer what the C does.

### C. Forward normalization stays mandatory; the legacy dump keeps erroring

Rejected: the new C tests load an ordinary-polynomial ChebyMap dump with no `FSCL` cards and require the parent algorithm on it, and CH-8 records this divergence already.
The fields become `Option<Vec<f64>>`, present only when forward coefficients came with a box or a dump carried `FSCL` cards.
`ChebyMap::new` keeps slices for the forward bounds and ignores them when there are no forward coefficients, as C ignores its pointers; the `AST__NOBOX` constructor case for a missing forward box cannot arise through the Rust signature, and the inverse-box case, which the port refused with `Badin`, now reports `Nobox` with C's message.

## Design

### PolyMap (`polymap.rs`, `helpers/poly_tran.rs`)

- `set_tol_inverse(&mut self, v: f64) -> AstResult<()>`: `Attin` for non-finite or non-positive, message as C's.
  `set_niter_inverse(usize)` cannot see a negative value; its docs say so.
- Loader: `IterInv` non-zero on a PolyMap with no forward coefficients or `nin != nout` is left unset; `NiterInv < 0` is left unset; `TolInv <= 0` or non-finite is left unset.
  No error in any of these cases.
- `compute_jacobian_terms_from`: a column with no surviving terms gets one term, coefficient zero, all powers zero, output axis 1, so the derivative PolyMap has a defined forward transformation that returns zero.
- `replace_transformation(map, source, forward, acc, maxacc, maxorder, lbnd, ubnd)`: `source` is sampled; `map` is fitted and stored into.
  `poly_tran` passes the caller's `self` as `source` and the clone as `map`.
- `store_terms` already clears the Jacobian and seed caches.

### ChebyMap (`chebymap.rs`)

- Fields: `lbnd_f`, `ubnd_f`, `scale_f`, `offset_f` become `Option<Vec<f64>>`; the inverse set already is.
  New lazily built caches `jacobian: RefCell<Option<Vec<ChebyMap>>>` and `lintrunc: RefCell<Option<DynMapping>>`, cleared whenever coefficients or the box change (the fit path's `store_terms` and `set_fit_box`).
- `axis_bounds(scale, offset) -> Option<(f64, f64)>`: C's `AxisBounds`, including the inward nudge by `nextafter` until the bound evaluates without BAD.
- `domain()`: C's `ChebyDomain` on `AxisBounds` with the original `nin`/`nout` and `fwd_o`.
- `poly_tran`: n-axis box, `AxisBounds` for a missing bound, descending box accepted, `Nobox` per axis.
- `new`/`build`: `Nobox` when inverse coefficients come without an inverse box; forward bounds ignored when the forward series is empty; no `set_iter_inverse(false)`.
- Attributes: `iter_inverse`/`set_iter_inverse`/`test_iter_inverse`/`clear_iter_inverse`, the `niter_inverse` quartet (default 10 with a forward normalization, else the PolyMap default) and the `tol_inverse` quartet, delegating to the embedded PolyMap.
  Dump writes their real state; the loader reads them as PolyMap's does.
- `jacobian()`: C's `GetJacobian`: for each output and input, the derivative of the first-kind series (orders n−1, n−3, … with coefficient 2n, order 0 getting n, times `scale_f[input]`), terms sorted and combined with `CompareDerivTerms`, an empty column as one zero coefficient, built as ChebyMaps on [−1, 1] with scale and offset copied, `IterInverse` off.
  No forward normalization: PolyMap's Jacobian terms.
- `linear_guess()`: C's `LinearGuess`: center `−offset/scale`, forward value and Jacobian columns at the center, a row singular when its norm is at most `SINGULAR_SLOPE` times `OutputScale`, fallback to the constant and linear Chebyshev terms, fallback to a PermMap returning the center; the MatrixMap inverse must give a finite seed; result `ShiftMap(−value) ∘ MatrixMap⁻¹ ∘ ShiftMap(center)` in C's construction order, cached in `lintrunc`.
- `iter_inverse_transform()`: C's `IterInverse` with `IterSteps`, `MarkUnsolved`, `NudgeIntoDomain`, `GetIterDomain` (no usable domain on an axis: parent algorithm), the single nudge at a singular seed, stale-position forward re-evaluation, final-candidate check and BAD on exhaustion.
  Positions whose target has a BAD or non-finite coordinate are BAD.
- `transform_into`: the inverse branch calls `iter_inverse_transform` when `poly.iter_inverse()` is true, else the polynomial evaluator as now.
- `has_inverse()`: unchanged; it follows the embedded PolyMap, so a forward-only square ChebyMap now reports an inverse.
- `PolyPowers`: the forward branch uses monomial powers when the forward normalization is absent.
- Equality, merge, dump: a `None` forward normalization is written as no `FSCL`/`FOFF` cards and compared as C compares a NULL `scale_f`.

### FitsChan

The downcast search already excludes a ChebyMap; a `//` comment cites the C exclusion and `testsipcheby` is ported as the gate.

### Tests

- `tests/test_chebyinverse.rs` (new, mappings area): every `testchebyinverse.c` check the public API reaches (`domain`, inverse transforms, the `niter_inverse` default, dump round trips, `poly_tran`, cloning, the forward/inverse box checks).
  The checks of `astGetJacobian` and `astLinearGuess` go in `#[cfg(test)] mod tests` inside `chebymap.rs`, the precedent being the other mapping files' in-module tests.
- `test_chebymap.rs`: Error 4 flipped to the new C expectation; tests 610–613, 620–622, `inverse_tests`, `polytran_tests`, and the 690–695 renumbering.
- `test_polymap.rs`: 8034–8051.
- `test_polymapinv.rs`: the flipped dump case and the `NiterInv = -1`/`TolInv = 0` dump.
- `test_fitschan_wcs_write.rs`: `testsipcheby`.
- `testthreads.c`: not applicable; `testyamlchan.c`: deferred; both noted in the tracker rows.

### Fixtures, oracles, gates

The fixture tree is re-mirrored with `rsync`.
`test_transform_oracle.rs` pins, `test_verification_ledger.rs` counts, PLAN §6 counts and `BENCH_SECTIONS` follow the files, each read from the tree rather than assumed.
The stale `tnx-cheb` diagnosis in `test_transform_oracle.rs` is replaced by upstream's corrected text.
Probes are captured at the old pin from the existing `build/` (still `f1473813`) before the rebuild, and at the new pin after it; text probes the range changes are rewritten, floating-point captures are not.

## What is left to the builder

- The exact Rust spelling of the C locals in the solver (names, loop shapes), kept close to C for diffability.
- Whether the Jacobian ChebyMaps are evaluated through `transform_into` or a direct call into the polynomial evaluator; C calls `astTransform` and the port follows unless the bits differ.
- The audit re-anchoring that `reanchor-citations` reports as stuck, resolved row by row against the new C.

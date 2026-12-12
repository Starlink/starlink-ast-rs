# `MapMerge` audit — ChebyMap

C source: reference/starlink-ast/src/polymap.c
Rust: crates/starlink-ast/src/mappings/chebymap.rs
Audited: 2026-08-24 against pin d0346c0d
Citations: verified against pin 36790646
Extension points: classified

Uncited C steps:
- polymap.c:3701 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

`chebymap.c` defines no `MapMerge`. Only `polymap.c:2543 (fn astInitPolyMapVtab_)`
fills the slot, so a ChebyMap's `MapMerge` *is* PolyMap's,
`polymap.c:3742-4132 (fn MapMerge)`. The rows below are that body, audited
against the Rust ChebyMap.

Neither `chebymap.c` nor `polymap.c` sets the `Simplify` slot, so every reduction
a ChebyMap has is reached through this body: the base `Simplify` nominates a lone
ChebyMap in a list of one (`mapping.c:17003-17015 (fn Simplify)`) and calls
`MapMerge` on it. The port matches that by leaving `Mapping::simplified` at its
default.

The Rust ChebyMap does not delegate to `PolyMap::map_merge`
(`polymap.rs:1949-1971 (fn map_merge)`). It has its own
(`chebymap.rs:1974-2029 (fn map_merge)`), which runs the coefficient consolidation
through `PolyMap::consolidated_terms`
(`polymap.rs:978-1022 (fn consolidated_terms)`) and then falls through to the
shared direct merge; the neighbor cancellation is
`ChebyMap::try_merge` (`chebymap.rs:1933-1972 (fn try_merge)`).

C's linear replacement is there too, reached through
`PolyMap::linear_replacement` (`polymap.rs:1037-1100 (fn linear_replacement)`) with
the ChebyMap's own `scale_f` / `offset_f` passed as the normalization. Until AST
9.5.0 that half dropped the Chebyshev domain scaling and so changed the
transformation, and the port declined it; upstream `abe5baae` folds the
normalization into the matrix and the offsets, and the port follows.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned index to -1 | polymap.c:3742-3743 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | polymap.c:3745-3746 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Save a pointer to the nominated PolyMap | polymap.c:3748-3749 (fn MapMerge) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | See if the PolyMap can be replaced by a simpler Mapping, without reference to its neighbors | polymap.c:3751-3753 (fn MapMerge) | chebymap.rs:1996-2026 (fn map_merge) | architecture | ported |
| 5 | Get the input and output counts of the transformation as constructed | polymap.c:3755-3763 (fn MapMerge) | polymap.rs:1050-1051 (fn linear_replacement) | architecture | ported |
| 6 | Take a deep copy to modify | polymap.c:3765-3767 (fn MapMerge) | chebymap.rs:2018-2019 (fn map_merge) | architecture | ported |
| 7 | Combine coefficients that refer to the same combination of input powers, forward then inverse | polymap.c:3769-3875 (fn MapMerge) | polymap.rs:978-1022 (fn consolidated_terms) | architecture | ported |
| 8 | If any transformation changed, store the new PolyMap in place of the old and report a change | polymap.c:3877-3890 (fn MapMerge) | polymap.rs:1017-1021 (fn consolidated_terms), chebymap.rs:2024-2025 (fn map_merge) | architecture | ported |
| 9 | Test whether the forward transformation is linear, accumulating an offset vector and a matrix with the input normalization folded in | polymap.c:3892-4009 (fn MapMerge) | polymap.rs:1042-1087 (fn linear_replacement), chebymap.rs:2006-2008 (fn map_merge) | architecture | ported |
| 10 | If it is linear, build the ShiftMap and MatrixMap and compose them | polymap.c:4011-4022 (fn MapMerge) | polymap.rs:1089-1099 (fn linear_replacement) | architecture | ported |
| 11 | Replace the PolyMap in the list with that composition | polymap.c:4024-4031 (fn MapMerge) | chebymap.rs:2010 (fn map_merge) | architecture | ported |
| 12 | Return the index of the first modified element | polymap.c:4032-4034 (fn MapMerge) | chebymap.rs:2011 (fn map_merge) | architecture | ported |
| 13 | Free the offset and matrix arrays | polymap.c:4036-4039 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 14 | Otherwise see if the PolyMap can be merged with a neighbor | polymap.c:4045-4047 (fn MapMerge) | chebymap.rs:2028 (fn map_merge) | architecture | ported |
| 15 | The only merge available is a PolyMap with its own inverse, in series | polymap.c:4049-4053 (fn MapMerge) | chebymap.rs:1940-1947 (fn try_merge) | architecture | ported |
| 16 | Temporarily set the nominated PolyMap's Invert flag to the requested value | polymap.c:4055-4059 (fn MapMerge) | chebymap.rs:1957-1961 (fn try_merge) | architecture | ported |
| 17 | Read the nominated PolyMap's shape at that orientation | polymap.c:4061-4063 (fn MapMerge) | chebymap.rs:1970 (fn try_merge) | architecture | ported |
| 18 | Take each neighbor in turn, skipping one that does not exist or is not a PolyMap | polymap.c:4065-4075 (fn MapMerge) | mappings/simplify.rs:1696-1717 (fn default_map_merge) | architecture | ported |
| 19 | Require the neighbor to be used in the opposite direction | polymap.c:4077-4078 (fn MapMerge) | chebymap.rs:1944-1946 (fn try_merge) | architecture | ported |
| 20 | Set the neighbor's Invert flag so the equality test compares like with like | polymap.c:4080-4088 (fn MapMerge) | chebymap.rs:1962-1964 (fn try_merge) | architecture | ported |
| 21 | Use astEqual to check the coefficients and the rest are equal | polymap.c:4090-4092 (fn MapMerge) | chebymap.rs:1965-1967 (fn try_merge), chebymap.rs:2036-2067 (fn equal) | architecture | ported |
| 22 | Re-instate the neighbor's Invert flag | polymap.c:4094-4095 (fn MapMerge) | -- | ceremony | n/a: the two ChebyMaps are compared as copies, so the list entries are never mutated and nothing is restored |
| 23 | Move on if the neighbor differs | polymap.c:4097-4099 (fn MapMerge) | chebymap.rs:1965-1967 (fn try_merge) | architecture | ported |
| 24 | Replace both entries with UnitMaps and leave the loop | polymap.c:4101-4123 (fn MapMerge) | chebymap.rs:1970-1971 (fn try_merge), mappings/simplify.rs:1770-1777 (fn default_map_merge) | architecture | ported |
| 25 | Re-instate the nominated PolyMap's Invert flag if it was not replaced | polymap.c:4126-4128 (fn MapMerge) | -- | ceremony | n/a: nothing was mutated, so nothing is restored |
| 26 | Return the result | polymap.c:4131-4132 (fn MapMerge) | chebymap.rs:2028 (fn map_merge) | ceremony | ported |

## Rows 16 to 21 — the comparison is `astEqual`, both here and in C

C forces both ChebyMaps' stored `Invert` flags to the direction the list applies
to the nominated one and then calls `astEqual`
(`polymap.c:4055-4088 (fn MapMerge)`). For a ChebyMap that reaches
`chebymap.c::Equal` (`chebymap.c:571-679 (fn Equal)`): the comparison inherited
from PolyMap, then the two bounding boxes. The inherited half rejects a pair whose
`Invert` flags differ (`polymap.c:895-900 (fn Equal)`) and the two entries here
are used in opposite directions by construction (row 19), so the forcing is not
an optimization — without it the comparison could never succeed. What it compares,
once both flags read the same, is each transformation as constructed.

`ChebyMap::try_merge` forces the two directions on clones and calls `equal`, which
is why rows 22 and 25 have nothing to restore. Comparing the bounding boxes and
the forward terms in the merge instead reaches a *weaker* predicate: the inherited
half also compares the inverse coefficient counts and maximum powers
(`polymap.c:847-865 (fn Equal)`), so a pair whose inverse transformations have
different shapes cancels under the hand-rolled test and stands in C. The oracle
leaves such a pair as a CmpMap of two ChebyMaps; PLAN.md §10.30 records the fix
and `chebymap_does_not_cancel_when_the_inverse_shapes_differ` is the control.

Going through `equal` also inherits whatever the PolyMap comparison does with the
inverse coefficient *values*. Until AST 9.5.0 that block compared the forward
ones a second time, so a pair agreeing on their forward transformations, their
bounding boxes and the *shape* of their inverses canceled however far apart their
inverse coefficients were; upstream `ec86cfaf` compares the inverse
transformation's own coefficients and powers, and ChebyMap picks that up through
`self.poly.equal` (`chebymap.rs:2036 (fn equal)`).
`docs/issues/c-library-quirks.md` carries the history.

## Rows 9 to 11 — the linear replacement, with the normalization folded in

C's linearity test reads `pmap0->ncoeff_f` and the coefficient arrays directly
(`polymap.c:3910 (fn MapMerge)`). Until AST 9.5.0 nothing there distinguished a
Chebyshev basis from a power basis: a first-order Chebyshev term is affine in the
input, but only after the domain scaling the ChebyMap's `lbnd`/`ubnd` define, and
that scaling took no part in the matrix and offset C accumulated. Settled on the
oracle at the time: it dropped the scaling. A one-input ChebyMap over bounds
`[0,10]` holding the single term `2 * T_1` computes `0.4x - 2`, and `astSimplify`
returned a ZoomMap with `Zoom = 2`, so `x = 0, 1, 10` gave `0, 2, 20` where the
ChebyMap gives `-2, -1.6, 2`. The port declined the step, and
`cheby_linear_lone_reduce` was its one `C_DEFECT_EXCLUDED` fixture row.

Upstream `abe5baae` fetches the normalization from the nominated Mapping when it
is a ChebyMap (`polymap.c:3912-3918 (fn MapMerge)`) and folds it in: only
`T0(z) = 1` and `T1(z) = z` have degree one or less, so a term the linearity test
accepts is linear in the input as well as in `z`, and a term `c*T1(z_j)`
contributes `c*scale_j` to the matrix and `c*offset_j` to the constant term. Both
arrays accumulate rather than assign, because an output can now collect a constant
contribution from each of its linear terms as well as from its own constant term
(`polymap.c:3983-4002 (fn MapMerge)`).

The port has C's one seam, not two: `PolyMap::linear_replacement(terms, norm)`
takes C's `norm_scale` / `norm_offset` pair as its `norm` argument, `ChebyMap`
passes its `scale_f` / `offset_f` and `PolyMap` passes `None`. The `[0,10]`
ChebyMap now reduces to a WinMap with `Scl1 = 0.4` and `Sft1 = -2`, which is what
`cheby_linear_lone_reduce` records, and that row is compared byte for byte like
any other. `a_linear_chebymap_reduces_with_its_normalisation_folded_in` and
`a_linear_chebymap_accumulates_each_outputs_constant_contributions` in
`test_chebymap.rs` pin the two parts of the fix separately.

## Rows 4 to 8 and 12 — the consolidation half, ported

Combining coefficients that use the same set of input powers
(`polymap.c:3769-3890 (fn MapMerge)`) is basis-independent: two `T_2` terms for
one output add exactly as two `x^2` terms do. `PolyMap::consolidated_terms` is
that half on its own, reachable from both classes, and `ChebyMap::map_merge` calls
it and rebuilds a ChebyMap with the same bounds. There is no ChebyMap test inside
PolyMap's body and no PolyMap test inside ChebyMap's; each class calls what
applies to it.

Row 6 is C's deep copy. The Rust consolidation returns new term vectors instead,
so nothing is copied to be edited in place, and the rebuilt ChebyMap carries the
stored `Invert` flag as C's copy does. Row 8's replacement inherits the list
entry's applied direction rather than absorbing it, matching
`PolyMap::map_merge`.

`cap_cheby_consolidate` is the fixture: two forward `T_2` coefficients of 1.5 and
2.5 become one of 4, with a `T_3` term present so C stays out of the linear
branch. It fails byte-exactly without `ChebyMap::map_merge`.

## Rows 4 to 12 — the reduction is a step of the merge

The replace-with-simpler half is the head of C's `MapMerge`, not a separate
`Simplify` override, so a ChebyMap reduces only inside the merge loop — which is
what stops the `IsSimp` card landing on a leaf C never stamps. It is also what
makes the `Ident` guard reach this half: C's public dispatcher returns before any
per-class `MapMerge` runs when the nominated Mapping's `Ident` is set
(`mapping.c:24589 (fn astMapMerge_)`), so an identified ChebyMap keeps its
coefficients as constructed even when the tree around it simplifies. The port
applies that guard in `dispatch_map_merge`
(`mappings/simplify.rs:1532-1683 (fn dispatch_map_merge)`), which is how
`ChebyMap::map_merge` gets it; see PLAN.md §10.29.

## Row 24 — C leaves two UnitMaps, the port leaves one entry

C overwrites both list elements with a UnitMap and returns the lower index, so a
cancelling pair becomes two adjacent UnitMaps that a later pass removes. The port
composes the pair into a single UnitMap and closes the gap in `default_map_merge`,
returning the same index. The merge loop runs to convergence either way, and C's
own next pass strips the redundant UnitMap, so both routes settle on the same
list. The dimension is the one C uses: the input count of the pair as applied,
which is the nominated ChebyMap's effective `nin`
(`chebymap.rs:1969-1970 (fn try_merge)`).

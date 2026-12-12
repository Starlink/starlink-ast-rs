# `MapMerge` audit — PolyMap

C source: reference/starlink-ast/src/polymap.c
Rust: crates/starlink-ast/src/mappings/polymap.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 4202290b
Extension points: classified

Uncited C steps:
- polymap.c:3701 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step


C's body runs `polymap.c:3742-4132 (fn MapMerge)` in two halves: consolidate the
coefficients and, if the result is linear, replace the PolyMap with a ShiftMap and
MatrixMap; then, failing that, cancel the PolyMap against an adjacent inverse
PolyMap.

`PolyMap::map_merge` is `polymap.rs:1949-1971 (fn map_merge)`; the two reductions
it runs before it looks at a neighbor are `PolyMap::replace_with_simpler`
(`polymap.rs:1115-1159 (fn replace_with_simpler)`), and the neighbor half is
`PolyMap::try_merge` (`polymap.rs:1978-2016 (fn try_merge)`) reached through
`default_map_merge`.

ChebyMap inherits this whole body in C, and in the port too: both halves are
shared, the consolidation through `PolyMap::consolidated_terms` and the linear
replacement through `PolyMap::linear_replacement`, which takes the ChebyMap's
input normalization as an argument. What differs is only which of them
`ChebyMap::map_merge` calls and with what, which is audited separately in
`chebymap.md`.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | polymap.c:3742-3743 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | polymap.c:3745-3746 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Save a pointer to the nominated PolyMap | polymap.c:3748-3749 (fn MapMerge) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | See if the PolyMap can be replaced by something simpler, without reference to its neighbors | polymap.c:3751-3753 (fn MapMerge) | polymap.rs:1955-1968 (fn map_merge) | architecture | ported |
| 5 | Get the input and output counts of the transformation as constructed | polymap.c:3755-3763 (fn MapMerge) | polymap.rs:1050-1051 (fn linear_replacement) | architecture | ported |
| 6 | Take a deep copy to modify | polymap.c:3765-3767 (fn MapMerge) | polymap.rs:1137-1158 (fn replace_with_simpler) | architecture | ported |
| 7 | Combine coefficients that refer to the same combination of input powers, forward then inverse | polymap.c:3769-3875 (fn MapMerge) | polymap.rs:978-1022 (fn consolidated_terms) | architecture | ported |
| 8 | If any transformation changed, store the new PolyMap in place of the old and report a change | polymap.c:3877-3890 (fn MapMerge) | polymap.rs:1017-1021 (fn consolidated_terms), polymap.rs:1119-1124 (fn replace_with_simpler) | architecture | ported |
| 9 | Test whether the forward transformation is linear, accumulating an offset vector and a matrix with the input normalization folded in | polymap.c:3892-4009 (fn MapMerge) | polymap.rs:1042-1087 (fn linear_replacement) | architecture | ported |
| 10 | If it is linear, build the ShiftMap and MatrixMap and compose them | polymap.c:4011-4022 (fn MapMerge) | polymap.rs:1089-1099 (fn linear_replacement) | architecture | ported |
| 11 | Replace the PolyMap in the list with that composition | polymap.c:4024-4031 (fn MapMerge) | polymap.rs:1964-1966 (fn map_merge) | architecture | ported |
| 12 | Return the index of the first modified element | polymap.c:4032-4034 (fn MapMerge) | polymap.rs:1967 (fn map_merge) | architecture | ported |
| 13 | Free the offset and matrix arrays | polymap.c:4036-4039 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 14 | Otherwise see if the PolyMap can be merged with a neighbor | polymap.c:4045-4047 (fn MapMerge) | polymap.rs:1970 (fn map_merge) | architecture | ported |
| 15 | The only merge available is a PolyMap with its own inverse, in series | polymap.c:4049-4053 (fn MapMerge) | polymap.rs:1985-1992 (fn try_merge) | architecture | ported |
| 16 | Temporarily set the nominated PolyMap's Invert flag to the requested value | polymap.c:4055-4059 (fn MapMerge) | polymap.rs:2000-2004 (fn try_merge) | architecture | ported |
| 17 | Read the nominated PolyMap's shape at that orientation | polymap.c:4061-4063 (fn MapMerge) | polymap.rs:2012-2014 (fn try_merge) | architecture | ported |
| 18 | Take each neighbor in turn, skipping one that does not exist or is not a PolyMap | polymap.c:4065-4075 (fn MapMerge) | mappings/simplify.rs:1696-1717 (fn default_map_merge) | architecture | ported |
| 19 | Require the neighbor to be used in the opposite direction | polymap.c:4077-4078 (fn MapMerge) | polymap.rs:1989-1991 (fn try_merge) | architecture | ported |
| 20 | Set the neighbor's Invert flag so the equality test compares like with like | polymap.c:4080-4088 (fn MapMerge) | polymap.rs:2005-2007 (fn try_merge) | architecture | ported |
| 21 | Use astEqual to check the coefficients and the rest are equal | polymap.c:4090-4092 (fn MapMerge) | polymap.rs:2008-2010 (fn try_merge), polymap.rs:2018-2054 (fn equal) | architecture | ported |
| 22 | Re-instate the neighbor's Invert flag | polymap.c:4094-4095 (fn MapMerge) | -- | ceremony | n/a: the two PolyMaps are compared as copies, so the list entries are never mutated and nothing is restored |
| 23 | Move on if the neighbor differs | polymap.c:4097-4099 (fn MapMerge) | polymap.rs:2008-2010 (fn try_merge) | architecture | ported |
| 24 | Otherwise replace both with UnitMaps and leave the loop | polymap.c:4101-4123 (fn MapMerge) | polymap.rs:2014-2015 (fn try_merge), mappings/simplify.rs:1770-1777 (fn default_map_merge) | architecture | ported |
| 25 | Re-instate the nominated PolyMap's Invert flag if it was not replaced | polymap.c:4126-4128 (fn MapMerge) | -- | ceremony | n/a: nothing was mutated, so nothing is restored |
| 26 | Return the result | polymap.c:4131-4132 (fn MapMerge) | polymap.rs:1970 (fn map_merge) | ceremony | ported |
| 27 | Setting or clearing IterInverse, NiterInverse or TolInverse clears the simplified record | polymap.c:6561 (fn astMAKE_CLEAR1), polymap.c:6567-6574 (fn astMAKE_SET1) | polymap.rs:378-379 (fn set_iter_inverse_as), polymap.rs:401 (fn clear_iter_inverse), polymap.rs:438-440 (fn set_niter_inverse), polymap.rs:511-512 (fn set_tol_inverse_as) | ceremony | ported |

## Row 7 — both directions, not just the applied one

C loops `for( check_fwd = 0; check_fwd < 2; check_fwd++ )` so the forward and
inverse coefficient sets are both consolidated. `replace_with_simpler` does the
same. Consolidating only the current direction leaves a SIP inverse polynomial
holding its identity term and its linear correction as two separate
coefficients, which the SIP extractor then reads one of.

## Row 8 — "did anything change?" is a flag, not a fingerprint

C carries a `mod` flag through the consolidation. The port cannot use a
structural fingerprint in its place: consolidating the *inverse* coefficients
leaves the forward transformation, and so the fingerprint, untouched.
`consolidated_terms` compares both coefficient counts against the originals
(`polymap.rs:1013-1019 (fn consolidated_terms)`) for that reason, and returns
`None` — no replacement — only when neither moved.

## Row 4 — built from the constructed transformation, not the applied one

C builds the replacement from the transformation as constructed, before any
inversion, and leaves `invert_list` alone, so the replacement inherits the
entry's applied direction rather than absorbing it. `replace_with_simpler` reads
`self.forward` / `self.inverse` and the struct's own coordinate counts, never the
orientation-aware accessors, so the stored `Invert` flag selects nothing; the
entry's flag is carried over unchanged at `polymap.rs:1965-1966 (fn map_merge)`.

## Row 9 — what makes a PolyMap linear is the forward coefficients, nothing else

C's guard is `if( pmap0->ncoeff_f && nout == nin )` (`polymap.c:3910 (fn MapMerge)`):
a constructed forward transformation and matching coordinate counts. It then
fills a zero-initialized offset vector and coefficient matrix from the
consolidated terms, so a forward transformation whose coefficients all cancel —
`+1.0 x` and `-1.0 x` over the same power — is linear with every element zero,
and C reduces it to a diagonal MatrixMap of zeros. The linearity test
(`polymap.rs:1052-1057 (fn linear_replacement)`) reads `forward_defined()` and
`nin == nout` and nothing else for that reason; requiring a non-empty
consolidated set instead left an empty PolyMap where C leaves a MatrixMap.

Both arrays accumulate rather than assign (`polymap.c:3983-4002 (fn MapMerge)`),
which is what lets one output collect a constant contribution from several terms.
For a PolyMap that only matters when the consolidation has left two terms over
the same powers; for a ChebyMap, whose coefficients belong to a series in the
normalized input, every linear term carries a constant with it, so the
accumulation is load-bearing. That normalization is the `norm` argument
`linear_replacement` takes, and `chebymap.md` audits the ChebyMap side of it.

## Row 10 — the composition's shape is `astSimplify`'s answer, not one chosen here

C does not decide what a linear PolyMap becomes. It builds the ShiftMap and the
MatrixMap from the accumulated offsets and matrix, composes them in series and
simplifies the pair:

```c
         sm = astShiftMap( nout, offsets, " ", status );
         mm = astMatrixMap( nin, nout, 0, matrix, " ", status );
         cm = astCmpMap( mm, sm, 1, " ", status );
         new = astSimplify( cm );
```

`linear_replacement` builds the same two Mappings, composes them the same way
round and calls `simplify` on the pair (`polymap.rs:1094-1099 (fn linear_replacement)`). Deriving the
shape here instead — a bare MatrixMap when every offset is zero, a WinMap when
the matrix is diagonal — reaches the same Mapping by a different route and loses
what the call also does: `astSimplify` stamps whatever it returns
(`mapping.c:25152 (fn astSimplify_)`), so the replacement carries the `IsSimp` card C's reference
shows on it. `lsst.simp` is what pins that.

## Rows 4 to 12 — the reduction is a step of the merge

Both replace-with-simpler steps are the head of C's `MapMerge`, not a separate
`Simplify` override: `polymap.c` has no `Simplify` vtab slot, and the base
`Simplify` reaches this body by nominating the PolyMap in a list of one
(`mapping.c:17003-17015 (fn Simplify)`). `replace_with_simpler` is called from
`map_merge` alone (`polymap.rs:1964 (fn map_merge)`), so a PolyMap reduces only inside the merge
loop — which is what stops the `IsSimp` card landing on a leaf C never stamps.

It is also what makes the `Ident` guard reach this half. C's public dispatcher
returns before any per-class `MapMerge` runs when the nominated Mapping's `Ident`
attribute is set (`mapping.c:24589 (fn astMapMerge_)`), so an identified PolyMap
keeps its coefficients as constructed even when the tree around it simplifies.
The port applies the same guard in one place, `dispatch_map_merge`
(`mappings/simplify.rs:1515-1683 (fn dispatch_map_merge)`), which is how every
call site gets it; see PLAN.md §10.29.

## Rows 16 to 21 — the Invert forcing is what makes the comparison possible

`PolyMap`'s own `Equal` refuses a pair whose `Invert` flags differ
(`polymap.c:895-900 (fn Equal)`), and the two list entries being considered here
are used in opposite directions by construction (row 19). The forcing at rows 16
and 20 is therefore not an optimization: without it the comparison could never
succeed. What it compares, once both flags read the same, is each transformation
as constructed.

`try_merge` forces the two directions on clones rather than on the list entries,
which is why rows 22 and 25 have nothing to restore. The comparison itself is
`PolyMap::equal`, C's `Equal` slot.

That slot had a copy-paste bug until AST 9.5.0: the block that should compare the
inverse coefficient values and power patterns compared the forward ones a second
time, so two PolyMaps agreeing on their forward transformations and on the *shape*
of their inverses canceled however far apart their inverse coefficients were.
`PolyMap::equal` mirrored it while it stood. Upstream `ec86cfaf` compares the
inverse transformation's own coefficients and powers
(`polymap.c:847-865 (fn Equal)`), and the port now compares the inverse terms
exactly as it compares the forward ones
(`polymap.rs:2037-2053 (fn equal)`). `docs/issues/c-library-quirks.md` carries
the history.

## Row 24 — C leaves two UnitMaps, the port leaves one entry

C overwrites both list elements with a UnitMap and returns the lower index, so a
cancelling pair becomes two adjacent UnitMaps that a later pass removes. The port
composes the pair into a single UnitMap and closes the gap in `default_map_merge`,
returning the same index. The merge loop runs to convergence either way, and C's
own next pass strips the redundant UnitMap, so both routes settle on the same
list. The dimension is the one C uses: the input count of the pair as applied,
which is the nominated PolyMap's effective `nin` (`polymap.rs:2012-2014 (fn try_merge)`).

# `MapMerge` audit — SphMap

C source: reference/starlink-ast/src/sphmap.c
Rust: crates/starlink-ast/src/mappings/sphmap.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 591b351c
Extension points: classified

Uncited C steps:
- sphmap.c:732 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's body runs `sphmap.c:750-994 (fn MapMerge)` in two branches, both series-only: cancel a
SphMap against the SphMap that follows it in the opposite direction; and rewrite
a `SphMap(inverted), diagonal, SphMap(forward)` sandwich into
`WinMap, SphMap, SphMap`, adjusting `PolarLong`.

`SphMap::map_merge` (`sphmap.rs:344-351 (fn map_merge)`) delegates to
`simplify::sph_map_merge` (`mappings/simplify.rs:3612-3630 (fn sph_map_merge)`); the sandwich body is
`try_sphmap_diagonal_pattern_at` (`mappings/simplify.rs:3516-3600 (fn try_sphmap_diagonal_pattern_at)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 2 | Initialize the returned result to -1 | sphmap.c:750-751 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 3 | Check the global error status and bail out | sphmap.c:753-754 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Further initialization | sphmap.c:756-759 (fn MapMerge) | -- | ceremony | n/a: the sentinels C clears here are C's own — a null replacement Mapping, a "simplified" flag and an axis count — and the Rust code has no state to clear before the search begins |
| 4 | Handle series only, and only the nominated SphMap with the Mapping that follows it | sphmap.c:761-765 (fn MapMerge) | sphmap.rs:360-362 (fn try_merge) | architecture | ported |
| 5 | Take the indices of the two potential SphMaps | sphmap.c:766-769 (fn MapMerge) | mappings/simplify.rs:1759-1851 (fn default_map_merge) | architecture | ported |
| 6 | Require the second Mapping to be a SphMap | sphmap.c:770-774 (fn MapMerge) | sphmap.rs:367 (fn try_merge) | architecture | ported |
| 7 | An inverted SphMap followed by a forward one simplifies | sphmap.c:775-782 (fn MapMerge) | sphmap.rs:390-397 (fn try_merge) | architecture | ported |
| 8 | A forward SphMap followed by an inverted one simplifies only under the extra condition C names | sphmap.c:783-792 (fn MapMerge) | sphmap.rs:398-407 (fn try_merge) | architecture | ported |
| 9 | Create a UnitMap to replace the pair | sphmap.c:793-797 (fn MapMerge) | sphmap.rs:408 (fn try_merge) | architecture | ported |
| 10 | Annul the two SphMap pointers | sphmap.c:798-802 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 11 | Insert the replacement and initialize its invert flag | sphmap.c:803-807 (fn MapMerge) | mappings/simplify.rs:1759-1851 (fn default_map_merge) | architecture | ported |
| 12 | Close the gap, clear the vacated slots, and return the first modified index | sphmap.c:808-826 (fn MapMerge) | mappings/simplify.rs:1759-1851 (fn default_map_merge) | architecture | ported |
| 13 | Otherwise look for an inverted SphMap followed by a ZoomMap or diagonal MatrixMap and then a SphMap | sphmap.c:827-841 (fn MapMerge) | mappings/simplify.rs:3521-3531 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 14 | Require the third Mapping to be a non-inverted SphMap | sphmap.c:842-846 (fn MapMerge) | mappings/simplify.rs:3533-3537 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 15 | Require the middle Mapping to be a ZoomMap, or a diagonal MatrixMap whose diagonal elements have equal magnitude | sphmap.c:847-893 (fn MapMerge) | mappings/simplify.rs:3539-3548 (fn try_sphmap_diagonal_pattern_at), mappings/simplify.rs:3638-3651 (fn extract_3d_diagonal) | architecture | ported |
| 16 | Only proceed if all those conditions held | sphmap.c:894-896 (fn MapMerge) | mappings/simplify.rs:3546-3548 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 17 | Create a WinMap that modifies the longitude and latitude values | sphmap.c:897-900 (fn MapMerge) | mappings/simplify.rs:3582-3585 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 18 | Store scales and offsets that depend only on the signs of the diagonal elements | sphmap.c:901-930 (fn MapMerge) | mappings/simplify.rs:3550-3564 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 19 | The target shape is `(WinMap, SphMap, SphMap)`, leaving an inverted-then-forward SphMap pair | sphmap.c:931-945 (fn MapMerge) | mappings/simplify.rs:3587-3598 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 20 | Modify PolarLong to account for the change from `(SphMap, MatrixMap)` to `(WinMap, SphMap)` | sphmap.c:946-957 (fn MapMerge) | mappings/simplify.rs:3572-3576 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 21 | Require the result to equal the second SphMap's PolarLong | sphmap.c:958-960 (fn MapMerge) | mappings/simplify.rs:3577-3579 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 22 | Copy the first SphMap and set its new PolarLong | sphmap.c:961-967 (fn MapMerge) | mappings/simplify.rs:3590-3591 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 23 | Annul the SphMap and the MatrixMap or ZoomMap | sphmap.c:968-971 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 24 | Put the modified SphMap in the slot the diagonal Mapping vacated | sphmap.c:972-976 (fn MapMerge) | mappings/simplify.rs:3595 (fn try_sphmap_diagonal_pattern_at), mappings/simplify.rs:3598 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 25 | Put the new WinMap where the first SphMap was | sphmap.c:977-980 (fn MapMerge) | mappings/simplify.rs:3596 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 26 | Return the index of the first modified element | sphmap.c:981-984 (fn MapMerge) | mappings/simplify.rs:3626 (fn sph_map_merge) | architecture | ported |
| 27 | Free resources | sphmap.c:985-989 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 28 | Clear the returned result if an error occurred | sphmap.c:990-992 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 29 | Return the result | sphmap.c:993-994 (fn MapMerge) | mappings/simplify.rs:3629 (fn sph_map_merge) | architecture | ported |
| 30 | Setting or clearing PolarLong or UnitRadius clears the simplified record | sphmap.c:1355-1357 (fn astMAKE_CLEAR1), sphmap.c:1397-1399 (fn astMAKE_CLEAR1) | sphmap.rs:131-138 (fn set_unit_radius), sphmap.rs:189-196 (fn set_polar_long) | ceremony | ported |

## Row 15 — the Invert flag is deliberately ignored

C reads the diagonal without consulting the middle Mapping's Invert flag
(`sphmap.c:840-841 (fn MapMerge)`), because only the *signs* of the diagonal elements matter to
the WinMap it builds and inversion does not change them. `extract_3d_diagonal`
(`mappings/simplify.rs:3638-3651 (fn extract_3d_diagonal)`) uses the forward matrix or factor for the same reason.

## Row 21 — the PolarLong check is what makes the rewrite legal

The rewrite is only valid if transforming the first SphMap's `PolarLong` through
the new WinMap lands on the second SphMap's `PolarLong`.
The longitude shift is free by whole turns, so both choose the number of turns that brings the two values closest (row 20) and add it to the shift and to the new `PolarLong`.
The port then checks the values at `mappings/simplify.rs:3577-3579 (fn try_sphmap_diagonal_pattern_at)` and declines if they differ, so the sandwich is not
rewritten when the two SphMaps disagree about the pole.

## Row 13 — the sandwich is tried only after the direct merge fails

C guards the second branch on `!simpler`. `sph_map_merge` reaches it only after
`default_map_merge` returned `None`, which is the same ordering.

## A lone SphMap has no reduction of its own

Both of C's branches need neighbors — a following SphMap, or a diagonal Mapping
and a second SphMap. `sphmap.c` has no `Simplify` vtab slot, so a SphMap on its
own is returned unchanged, and the base `Simplify` reaches this `MapMerge` by
nominating it in a list of one (`mapping.c:17003-17015 (fn Simplify)`). The port matches that
by implementing `map_merge` and leaving `Mapping::simplified` at its default, so
a lone SphMap can never be stamped as simplified in isolation.

# `MapMerge` audit — SphMap

C source: reference/starlink-ast/src/sphmap.c
Rust: crates/starlink-ast/src/mappings/sphmap.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin c0962e3d
Extension points: classified

Uncited C steps:
- sphmap.c:718 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's body runs `sphmap.c:734-969 (fn MapMerge)` in two branches, both series-only: cancel a
SphMap against the SphMap that follows it in the opposite direction; and rewrite
a `SphMap(inverted), diagonal, SphMap(forward)` sandwich into
`WinMap, SphMap, SphMap`, adjusting `PolarLong`.

`SphMap::map_merge` (`sphmap.rs:420-427 (fn map_merge)`) delegates to
`simplify::sph_map_merge` (`mappings/simplify.rs:3605-3623 (fn sph_map_merge)`); the sandwich body is
`try_sphmap_diagonal_pattern_at` (`mappings/simplify.rs:3517-3593 (fn try_sphmap_diagonal_pattern_at)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 2 | Initialize the returned result to -1 | sphmap.c:734-735 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 3 | Check the global error status and bail out | sphmap.c:737-738 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Further initialization | sphmap.c:740-743 (fn MapMerge) | -- | ceremony | n/a: the sentinels C clears here are C's own — a null replacement Mapping, a "simplified" flag and an axis count — and the Rust code has no state to clear before the search begins |
| 4 | Handle series only, and only the nominated SphMap with the Mapping that follows it | sphmap.c:745-749 (fn MapMerge) | sphmap.rs:436-438 (fn try_merge) | architecture | ported |
| 5 | Take the indices of the two potential SphMaps | sphmap.c:750-753 (fn MapMerge) | mappings/simplify.rs:1759-1832 (fn default_map_merge) | architecture | ported |
| 6 | Require the second Mapping to be a SphMap | sphmap.c:754-758 (fn MapMerge) | sphmap.rs:443 (fn try_merge) | architecture | ported |
| 7 | An inverted SphMap followed by a forward one simplifies | sphmap.c:759-766 (fn MapMerge) | sphmap.rs:466-473 (fn try_merge) | architecture | ported |
| 8 | A forward SphMap followed by an inverted one simplifies only under the extra condition C names | sphmap.c:767-776 (fn MapMerge) | sphmap.rs:474-483 (fn try_merge) | architecture | ported |
| 9 | Create a UnitMap to replace the pair | sphmap.c:777-781 (fn MapMerge) | sphmap.rs:484 (fn try_merge) | architecture | ported |
| 10 | Annul the two SphMap pointers | sphmap.c:782-786 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 11 | Insert the replacement and initialize its invert flag | sphmap.c:787-791 (fn MapMerge) | mappings/simplify.rs:1759-1832 (fn default_map_merge) | architecture | ported |
| 12 | Close the gap, clear the vacated slots, and return the first modified index | sphmap.c:792-810 (fn MapMerge) | mappings/simplify.rs:1759-1832 (fn default_map_merge) | architecture | ported |
| 13 | Otherwise look for an inverted SphMap followed by a ZoomMap or diagonal MatrixMap and then a SphMap | sphmap.c:811-825 (fn MapMerge) | mappings/simplify.rs:3522-3532 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 14 | Require the third Mapping to be a non-inverted SphMap | sphmap.c:826-830 (fn MapMerge) | mappings/simplify.rs:3534-3538 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 15 | Require the middle Mapping to be a ZoomMap, or a diagonal MatrixMap whose diagonal elements have equal magnitude | sphmap.c:831-877 (fn MapMerge) | mappings/simplify.rs:3540-3549 (fn try_sphmap_diagonal_pattern_at), mappings/simplify.rs:3631-3644 (fn extract_3d_diagonal) | architecture | ported |
| 16 | Only proceed if all those conditions held | sphmap.c:878-880 (fn MapMerge) | mappings/simplify.rs:3547-3549 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 17 | Create a WinMap that modifies the longitude and latitude values | sphmap.c:881-884 (fn MapMerge) | mappings/simplify.rs:3575-3578 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 18 | Store scales and offsets that depend only on the signs of the diagonal elements | sphmap.c:885-914 (fn MapMerge) | mappings/simplify.rs:3551-3565 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 19 | The target shape is `(WinMap, SphMap, SphMap)`, leaving an inverted-then-forward SphMap pair | sphmap.c:915-928 (fn MapMerge) | mappings/simplify.rs:3580-3591 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 20 | Modify PolarLong to account for the change from `(SphMap, MatrixMap)` to `(WinMap, SphMap)` | sphmap.c:929-932 (fn MapMerge) | mappings/simplify.rs:3569 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 21 | Require the result to equal the second SphMap's PolarLong | sphmap.c:933-935 (fn MapMerge) | mappings/simplify.rs:3570-3572 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 22 | Copy the first SphMap and set its new PolarLong | sphmap.c:936-942 (fn MapMerge) | mappings/simplify.rs:3583-3584 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 23 | Annul the SphMap and the MatrixMap or ZoomMap | sphmap.c:943-946 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 24 | Put the modified SphMap in the slot the diagonal Mapping vacated | sphmap.c:947-951 (fn MapMerge) | mappings/simplify.rs:3588 (fn try_sphmap_diagonal_pattern_at), mappings/simplify.rs:3591 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 25 | Put the new WinMap where the first SphMap was | sphmap.c:952-955 (fn MapMerge) | mappings/simplify.rs:3589 (fn try_sphmap_diagonal_pattern_at) | architecture | ported |
| 26 | Return the index of the first modified element | sphmap.c:956-959 (fn MapMerge) | mappings/simplify.rs:3619 (fn sph_map_merge) | architecture | ported |
| 27 | Free resources | sphmap.c:960-964 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 28 | Clear the returned result if an error occurred | sphmap.c:965-967 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 29 | Return the result | sphmap.c:968-969 (fn MapMerge) | mappings/simplify.rs:3622 (fn sph_map_merge) | architecture | ported |
| 30 | Setting or clearing PolarLong or UnitRadius clears the simplified record | sphmap.c:1396-1398 (fn astMAKE_CLEAR1), sphmap.c:1438-1440 (fn astMAKE_CLEAR1) | sphmap.rs:130-137 (fn set_unit_radius), sphmap.rs:188-195 (fn set_polar_long) | ceremony | ported |

## Row 15 — the Invert flag is deliberately ignored

C reads the diagonal without consulting the middle Mapping's Invert flag
(`sphmap.c:824-825 (fn MapMerge)`), because only the *signs* of the diagonal elements matter to
the WinMap it builds and inversion does not change them. `extract_3d_diagonal`
(`mappings/simplify.rs:3631-3644 (fn extract_3d_diagonal)`) uses the forward matrix or factor for the same reason.

## Row 21 — the PolarLong check is what makes the rewrite legal

The rewrite is only valid if transforming the first SphMap's `PolarLong` through
the new WinMap lands on the second SphMap's `PolarLong`. The port checks exactly
that at `mappings/simplify.rs:3569-3572 (fn try_sphmap_diagonal_pattern_at)`, and declines otherwise, so the sandwich is not
rewritten when the two SphMaps disagree about the pole.

## Row 13 — the sandwich is tried only after the direct merge fails

C guards the second branch on `!simpler`. `sph_map_merge` reaches it only after
`default_map_merge` returned `None`, which is the same ordering.

## A lone SphMap has no reduction of its own

Both of C's branches need neighbors — a following SphMap, or a diagonal Mapping
and a second SphMap. `sphmap.c` has no `Simplify` vtab slot, so a SphMap on its
own is returned unchanged, and the base `Simplify` reaches this `MapMerge` by
nominating it in a list of one (`mapping.c:17038-17050 (fn Simplify)`). The port matches that
by implementing `map_merge` and leaving `Mapping::simplified` at its default, so
a lone SphMap can never be stamped as simplified in isolation.

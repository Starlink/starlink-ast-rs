# `MapMerge` audit — ZoomMap

C source: reference/starlink-ast/src/zoommap.c
Rust: crates/starlink-ast/src/mappings/zoom.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin bd21b6d2
Extension points: classified

Uncited C steps:
- zoommap.c:712 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- zoommap.c:744 (fn MapMerge) — clears C's own sentinels, a null replacement Mapping and the elimination count and simplified flag; the Rust locals are initialized where they are declared
- zoommap.c:995 (fn MapMerge) — the error path annuls the replacement C allocated; a Rust replacement is an owned value dropped on the error return

C's body runs `zoommap.c:738-1176 (fn MapMerge)` in three parts: condense a run of ZoomMaps
and UnitMaps in series; the same in parallel; and, when neither condensed
anything, absorb the ZoomMap into an adjacent MatrixMap, WinMap or ShiftMap.

The Rust `ZoomMap::map_merge` (`zoom.rs:232-239 (fn map_merge)`) delegates to
`simplify::zoom_map_merge` (`mappings/simplify.rs:1019-1177 (fn zoom_map_merge)`), so Rust sites below are in
`mappings/simplify.rs` unless stated.

The last row is not part of `MapMerge` but of the rule that governs it: an
attribute setter whose value feeds the first part of the class's own `MapMerge`
must discard the simplified record.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | zoommap.c:738-739 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | zoommap.c:741-742 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | In series: obtain the effective zoom factor of the nominated Mapping | zoommap.c:749-758 (fn MapMerge) | mappings/simplify.rs:1045-1049 (fn zoom_map_merge) | architecture | ported |
| 4 | Search adjacent lower-numbered Mappings, accumulating the zoom factors of ZoomMaps and treating UnitMaps as unity | zoommap.c:759-786 (fn MapMerge) | mappings/simplify.rs:1051-1062 (fn zoom_map_merge) | architecture | ported |
| 5 | Search adjacent higher-numbered Mappings the same way | zoommap.c:787-806 (fn MapMerge) | mappings/simplify.rs:1064-1075 (fn zoom_map_merge) | architecture | ported |
| 6 | Count how many Mappings condensing the run would eliminate | zoommap.c:807-810 (fn MapMerge) | mappings/simplify.rs:1077 (fn zoom_map_merge) | architecture | ported |
| 7 | Decide whether the replacement can be a UnitMap | zoommap.c:811-815 (fn MapMerge) | mappings/simplify.rs:1078 (fn zoom_map_merge) | architecture | ported |
| 8 | Decide whether simplification is possible at all | zoommap.c:816-825 (fn MapMerge) | mappings/simplify.rs:1079 (fn zoom_map_merge) | architecture | ported |
| 9 | Obtain the input and output counts for the replacement Mapping | zoommap.c:826-835 (fn MapMerge) | mappings/simplify.rs:1100-1106 (fn zoom_map_merge) | architecture | ported |
| 10 | In parallel: obtain the nominated Mapping's coordinate counts | zoommap.c:836-843 (fn MapMerge) | mappings/simplify.rs:1159-1161 (fn zoom_map_merge) | architecture | ported |
| 11 | Search both directions for adjacent ZoomMaps and UnitMaps, accumulating coordinate counts | zoommap.c:844-877 (fn MapMerge) | mappings/simplify.rs:1117-1132 (fn zoom_map_merge) | architecture | ported |
| 12 | Build a per-axis zoom factor array, unity for each UnitMap axis | zoommap.c:878-919 (fn MapMerge) | mappings/simplify.rs:1134-1149 (fn zoom_map_merge) | architecture | ported |
| 13 | Note the minimum and maximum zoom factors encountered | zoommap.c:914-919 (fn MapMerge) | mappings/simplify.rs:1150-1155 (fn zoom_map_merge) | architecture | ported |
| 14 | Decide whether the replacement can be a single ZoomMap, a UnitMap, or a diagonal MatrixMap | zoommap.c:920-942 (fn MapMerge) | mappings/simplify.rs:1158-1161 (fn zoom_map_merge) | architecture | ported |
| 15 | Create that replacement | zoommap.c:943-957 (fn MapMerge) | mappings/simplify.rs:1159-1166 (fn zoom_map_merge) | architecture | ported |
| 16 | Free the zoom factor array | zoommap.c:958-961 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 17 | Replace the condensed run with the new Mapping, close the gap, and return the first modified index | zoommap.c:962-994 (fn MapMerge) | mappings/simplify.rs:1175-1176 (fn zoom_map_merge) | architecture | ported |
| 18 | If nothing condensed, and the ZoomMap is not first, try merging it with the previous Mapping | zoommap.c:1001-1011 (fn MapMerge) | mappings/simplify.rs:1089-1097 (fn zoom_map_merge) | architecture | ported |
| 19 | Absorb into a previous MatrixMap by scaling its elements | zoommap.c:1012-1027 (fn MapMerge) | matrix.rs:1225-1242 (fn try_merge) | architecture | ported |
| 20 | Absorb into a previous WinMap by scaling its coefficients | zoommap.c:1028-1044 (fn MapMerge) | zoom.rs:354-368 (fn try_merge) | architecture | ported |
| 21 | Absorb into a previous ShiftMap, producing a WinMap | zoommap.c:1045-1073 (fn MapMerge) | zoom.rs:354-368 (fn try_merge) | architecture | ported |
| 22 | If the previous Mapping absorbed nothing, and the ZoomMap is not last, consider the next Mapping | zoommap.c:1075-1080 (fn MapMerge) | mappings/simplify.rs:1097 (fn zoom_map_merge) | architecture | ported |
| 23 | Absorb into a following MatrixMap by scaling its elements | zoommap.c:1081-1094 (fn MapMerge) | matrix.rs:1225-1242 (fn try_merge) | architecture | ported |
| 24 | Absorb into a following WinMap by scaling its coefficients | zoommap.c:1095-1110 (fn MapMerge) | zoom.rs:354-368 (fn try_merge) | architecture | ported |
| 25 | Absorb into a following ShiftMap, producing a WinMap | zoommap.c:1111-1137 (fn MapMerge) | zoom.rs:354-368 (fn try_merge) | architecture | ported |
| 26 | If anything absorbed, annul the neighbor and the ZoomMap, and store the new Mapping over the neighbor with its Invert flag | zoommap.c:1139-1152 (fn MapMerge) | mappings/simplify.rs:1770-1775 (fn default_map_merge) | architecture | ported |
| 27 | Shuffle the later Mappings down, clear the vacated element, decrement the count and return the lower of the two indices | zoommap.c:1154-1168 (fn MapMerge) | mappings/simplify.rs:1775-1776 (fn default_map_merge) | architecture | ported |
| 28 | Clear the returned result if an error occurred | zoommap.c:1172-1173 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 29 | Return the result | zoommap.c:1175-1176 (fn MapMerge) | mappings/simplify.rs:1093-1097 (fn zoom_map_merge) | architecture | ported |
| 30 | Setting or clearing Zoom clears the simplified record, both orientations | zoommap.c:1707 (fn astMAKE_CLEAR1),1713 (fn astMAKE_SET1) | zoom.rs:107-146 (fn set_zoom) | ceremony | ported |

## Rows 7 and 8 — the lone ZoomMap is a run of one

`simpler = ngone > 0 || unit || where_inv` is what a ZoomMap nominated on its own
reduces by: a unit effective factor becomes a `UnitMap`, and an effectively
inverted one is rebuilt forward with the reciprocal factor. That is the whole of
C's replace-with-simpler half, and it is reached with `nmap == 1` because C's base
`Simplify` nominates the Mapping in a list of one (`mapping.c:16997-17009 (fn Simplify)`). The
`where_inv` term is the list's flag, not the object's, since `flatten` resets
every leaf to forward.

## Rows 18 to 25 — the ordering is deliberate

C tries the previous neighbor before the next one, and the port keeps that
order at `mappings/simplify.rs:1089-1097 (fn zoom_map_merge)`. It is observable when only one side is eligible,
for instance under a restricted simplify where the trailing Mapping is not
flagged. The pairwise fusion itself goes through `default_map_merge`, which
offers the pair to the neighbor first and to the ZoomMap second. That is why
rows 19 and 23 land in `matrix.rs`: scaling a *general* matrix by the zoom factor
is `MatrixMap::try_merge`'s MatZoom branch, which keeps an inverted MatrixMap
inverted and scales its stored values. Rows 20, 21, 24 and 25 land in
`ZoomMap::try_merge`'s cross-type branch, where the ZoomMap and a WinMap or
ShiftMap are both reduced to per-axis `(shift, scale)` terms and composed.

C writes each of the three absorbing branches twice, once against the previous
neighbor and once against the next, because it reaches into the neighbor's
representation itself. The port reaches the same six cases through one pairwise
`try_merge` per neighbor, so rows 19 to 21 and rows 23 to 25 land on the same
Rust sites; the side is the argument `default_map_merge` is called with.

## Row 30 — the convention, not just this class

`astMAKE_SET1` and `astMAKE_CLEAR1` for `Zoom` both call `astClearIsSimple`,
whose defining comment in `mapping.h` states the rule: a setter whose value feeds
the first part of the class's own `MapMerge` must discard the record. `Zoom` is
the whole of the transformation, so it feeds the run-condensing half of
`zoom_map_merge` directly.

`ZoomMap::set_zoom` clears both simplified records before it validates the new
factor, which is the order of C's comma expression — `astClearIsSimple` is its
first term, so a rejected zero still discards the record. There is no
`clear_zoom`: a constructed `ZoomMap` always carries a factor, so the attribute
has no unset state to return to.

See PLAN.md §9.2 for the whole convention and the classes it covers.

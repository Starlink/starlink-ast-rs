# `MapMerge` audit — ZoomMap

C source: reference/starlink-ast/src/zoommap.c
Rust: crates/starlink-ast/src/mappings/zoom.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 734d68ef
Extension points: classified

Uncited C steps:
- zoommap.c:712 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- zoommap.c:744 (fn MapMerge) — clears C's own sentinels, a null replacement Mapping and the elimination count and simplified flag; the Rust locals are initialized where they are declared
- zoommap.c:995 (fn MapMerge) — the error path annuls the replacement C allocated; a Rust replacement is an owned value dropped on the error return

C's body runs `zoommap.c:738-1176 (fn MapMerge)` in three parts: condense a run of ZoomMaps
and UnitMaps in series; the same in parallel; and, when neither condensed
anything, absorb the ZoomMap into an adjacent MatrixMap, WinMap or ShiftMap.

The Rust `ZoomMap::map_merge` (`zoom.rs:240-247 (fn map_merge)`) delegates to
`simplify::zoom_map_merge` (`mappings/simplify.rs:1106-1248 (fn zoom_map_merge)`), so Rust sites below are in
`mappings/simplify.rs` unless stated.

The last row is not part of `MapMerge` but of the rule that governs it: an
attribute setter whose value feeds the first part of the class's own `MapMerge`
must discard the simplified record.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | zoommap.c:738-739 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | zoommap.c:741-742 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | In series: obtain the effective zoom factor of the nominated Mapping | zoommap.c:749-758 (fn MapMerge) | mappings/simplify.rs:1132-1136 (fn zoom_map_merge) | architecture | ported |
| 4 | Search adjacent lower-numbered Mappings, accumulating the zoom factors of ZoomMaps and treating UnitMaps as unity | zoommap.c:759-786 (fn MapMerge) | mappings/simplify.rs:1138-1149 (fn zoom_map_merge) | architecture | ported |
| 5 | Search adjacent higher-numbered Mappings the same way | zoommap.c:787-806 (fn MapMerge) | mappings/simplify.rs:1151-1162 (fn zoom_map_merge) | architecture | ported |
| 6 | Count how many Mappings condensing the run would eliminate | zoommap.c:807-810 (fn MapMerge) | mappings/simplify.rs:1164 (fn zoom_map_merge) | architecture | ported |
| 7 | Decide whether the replacement can be a UnitMap | zoommap.c:811-815 (fn MapMerge) | mappings/simplify.rs:1165 (fn zoom_map_merge) | architecture | ported |
| 8 | Decide whether simplification is possible at all | zoommap.c:816-825 (fn MapMerge) | mappings/simplify.rs:1166 (fn zoom_map_merge) | architecture | ported |
| 9 | Obtain the input and output counts for the replacement Mapping | zoommap.c:826-835 (fn MapMerge) | mappings/simplify.rs:1171-1177 (fn zoom_map_merge) | architecture | ported |
| 10 | In parallel: obtain the nominated Mapping's coordinate counts | zoommap.c:836-843 (fn MapMerge) | mappings/simplify.rs:1230-1232 (fn zoom_map_merge) | architecture | ported |
| 11 | Search both directions for adjacent ZoomMaps and UnitMaps, accumulating coordinate counts | zoommap.c:844-877 (fn MapMerge) | mappings/simplify.rs:1188-1203 (fn zoom_map_merge) | architecture | ported |
| 12 | Build a per-axis zoom factor array, unity for each UnitMap axis | zoommap.c:878-919 (fn MapMerge) | mappings/simplify.rs:1205-1220 (fn zoom_map_merge) | architecture | ported |
| 13 | Note the minimum and maximum zoom factors encountered | zoommap.c:914-919 (fn MapMerge) | mappings/simplify.rs:1221-1226 (fn zoom_map_merge) | architecture | ported |
| 14 | Decide whether the replacement can be a single ZoomMap, a UnitMap, or a diagonal MatrixMap | zoommap.c:920-942 (fn MapMerge) | mappings/simplify.rs:1229-1232 (fn zoom_map_merge) | architecture | ported |
| 15 | Create that replacement | zoommap.c:943-957 (fn MapMerge) | mappings/simplify.rs:1230-1237 (fn zoom_map_merge) | architecture | ported |
| 16 | Free the zoom factor array | zoommap.c:958-961 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 17 | Replace the condensed run with the new Mapping, close the gap, and return the first modified index | zoommap.c:962-994 (fn MapMerge) | mappings/simplify.rs:1247-1248 (fn zoom_map_merge) | architecture | ported |
| 18 | If nothing condensed, and the ZoomMap is not first, try merging it with the previous Mapping | zoommap.c:1001-1011 (fn MapMerge) | mappings/simplify.rs:1167 (fn zoom_map_merge), mappings/simplify.rs:1087-1089 (fn zoom_absorb) | architecture | ported |
| 19 | Absorb into a previous MatrixMap by scaling its elements | zoommap.c:1012-1027 (fn MapMerge) | mappings/simplify.rs:1055-1057 (fn zoom_absorb) | architecture | ported |
| 20 | Absorb into a previous WinMap by scaling its coefficients | zoommap.c:1028-1044 (fn MapMerge) | mappings/simplify.rs:1058-1070 (fn zoom_absorb) | architecture | ported |
| 21 | Absorb into a previous ShiftMap, producing a WinMap | zoommap.c:1045-1073 (fn MapMerge) | mappings/simplify.rs:1071-1083 (fn zoom_absorb) | architecture | ported |
| 22 | If the previous Mapping absorbed nothing, and the ZoomMap is not last, consider the next Mapping | zoommap.c:1075-1080 (fn MapMerge) | mappings/simplify.rs:1090-1092 (fn zoom_absorb) | architecture | ported |
| 23 | Absorb into a following MatrixMap by scaling its elements | zoommap.c:1081-1094 (fn MapMerge) | mappings/simplify.rs:1055-1057 (fn zoom_absorb) | architecture | ported |
| 24 | Absorb into a following WinMap by scaling its coefficients | zoommap.c:1095-1110 (fn MapMerge) | mappings/simplify.rs:1058-1070 (fn zoom_absorb) | architecture | ported |
| 25 | Absorb into a following ShiftMap, producing a WinMap | zoommap.c:1111-1137 (fn MapMerge) | mappings/simplify.rs:1071-1083 (fn zoom_absorb) | architecture | ported |
| 26 | If anything absorbed, annul the neighbor and the ZoomMap, and store the new Mapping over the neighbor with its Invert flag | zoommap.c:1139-1152 (fn MapMerge) | mappings/simplify.rs:1093-1100 (fn zoom_absorb) | architecture | ported |
| 27 | Shuffle the later Mappings down, clear the vacated element, decrement the count and return the lower of the two indices | zoommap.c:1154-1168 (fn MapMerge) | mappings/simplify.rs:1101-1102 (fn zoom_absorb) | architecture | ported |
| 28 | Clear the returned result if an error occurred | zoommap.c:1172-1173 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 29 | Return the result | zoommap.c:1175-1176 (fn MapMerge) | mappings/simplify.rs:1102 (fn zoom_absorb) | architecture | ported |
| 30 | Setting or clearing Zoom clears the simplified record, both orientations | zoommap.c:1707 (fn astMAKE_CLEAR1),1713 (fn astMAKE_SET1) | zoom.rs:107-146 (fn set_zoom) | ceremony | ported |

## Rows 7 and 8 — the lone ZoomMap is a run of one

`simpler = ngone > 0 || unit || where_inv` is what a ZoomMap nominated on its own
reduces by: a unit effective factor becomes a `UnitMap`, and an effectively
inverted one is rebuilt forward with the reciprocal factor. That is the whole of
C's replace-with-simpler half, and it is reached with `nmap == 1` because C's base
`Simplify` nominates the Mapping in a list of one (`mapping.c:17003-17015 (fn Simplify)`). The
`where_inv` term is the list's flag, not the object's, since `flatten` resets
every leaf to forward.

## Rows 18 to 27 — absorption into a neighbor

C tries the previous neighbor before the next one, and so does `zoom_absorb`.
The order is observable when only one side is eligible, for instance under a
restricted simplify where the trailing Mapping is not flagged.
C reaches into the neighbor's representation itself, once for each side, and so
does the port, in one closure called with the side: a MatrixMap is scaled by
`MatrixMap::mtr_zoom`, C's `astMtrZoom`, which keeps an inverted MatrixMap
inverted; a WinMap is copied, set to the direction the list applies it in, and
its terms got, scaled and set back as `astWinTerms` gets and sets them, both
terms when the ZoomMap follows it and the scales alone when it precedes it; a
ShiftMap becomes a new WinMap whose scales are the factor.
The copy of a WinMap keeps its records of simplification, as `astCopy` does, and
that is what the read-back of the YamlChan write oracle's `pixsky-winmap-2` and
`skypix-winmap-2` shows: C's dump has `IsSimp = 1` on the WinMap a ZoomMap was
absorbed into.
The new Mapping replaces the neighbor with its own Invert as its direction in the
list, and the ZoomMap is removed.
C absorbs only in series; in parallel a ZoomMap that condensed nothing merges
with nothing.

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

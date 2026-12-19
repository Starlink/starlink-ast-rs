# `MapMerge` audit — WinMap

C source: reference/starlink-ast/src/winmap.c
Rust: crates/starlink-ast/src/mappings/winmap.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin b8c42f7b
Extension points: classified

Uncited C steps:
- winmap.c:1085 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:1139 (fn MapMerge) — initialization to silence a compiler warning; the Rust locals are initialized where they are declared
- winmap.c:2271 (fn MergeSeries) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:2294 (fn MergeSeries) — initialization of the returned index; the Rust signature returns `Option<usize>`
- winmap.c:2297 (fn MergeSeries) — the global status check; errors travel in `AstResult`
- winmap.c:2300 (fn MergeSeries) — initialization of the loop state; the Rust locals are initialized where they are declared
- winmap.c:2442 (fn MergeSeries) — freeing the copies of the terms; owned values are dropped
- winmap.c:2465 (fn MergeSeries) — freeing the uncertainties; owned values are dropped
- winmap.c:2126 (fn MergePair) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:2129 (fn MergePair) — initialization of the returned pointer; the Rust returns `Option`
- winmap.c:2132 (fn MergePair) — the global status check; errors travel in `AstResult`
- winmap.c:2044 (fn MergeClass) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:2048 (fn MergeClass) — the global status check; errors travel in `AstResult`
- winmap.c:2051 (fn MergeClass) — initialization of the returned class; `is_mergeable` returns a `bool`


C's body runs `winmap.c:1136-1866 (fn MapMerge)`, the longest `MapMerge` in the library. Six
parts: replace a zero-shift WinMap with a diagonal MatrixMap; merge with a run of
neighbors in series (`MergeSeries`, `winmap.c:2306-2469 (fn MergeSeries)`, rows 11
to 13 and 37 to 46); distribute the WinMap into a neighboring parallel CmpMap;
swap toward the nearest mergeable Mapping; merge with a neighbor in parallel;
and, only if nothing else fired, convert an all-unit-scale WinMap to a ShiftMap.

`WinMap::map_merge` (`winmap.rs:484-491 (fn map_merge)`) delegates to
`winmap_merge::win_map_merge` (`winmap_merge.rs:403-488 (fn win_map_merge)`), so Rust sites are in
`winmap_merge.rs` unless stated.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1, then check the global error status and bail out | winmap.c:1133-1137 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index, and errors travel in `AstResult` rather than an ambient status |
| 2 | Get the WinMap's axis count and a typed pointer to it | winmap.c:1144-1149 (fn MapMerge) | winmap_merge.rs:409-410 (fn win_map_merge) | architecture | ported |
| 3 | See if the WinMap can be replaced by something simpler, without reference to its neighbors | winmap.c:1150-1152 (fn MapMerge) | winmap_merge.rs:412-418 (fn win_map_merge) | architecture | ported |
| 4 | Test whether every shift term is exactly zero, using the raw stored terms | winmap.c:1153-1167 (fn MapMerge) | winmap_merge.rs:421 (fn win_map_merge) | architecture | ported |
| 5 | Temporarily set the WinMap's Invert attribute to the supplied value | winmap.c:1168-1176 (fn MapMerge) | winmap_merge.rs:410 (fn win_map_merge),418 (fn win_map_merge) | architecture | ported |
| 6 | Take the effective scale terms and, unless every one is undefined, build a diagonal MatrixMap from them | winmap.c:1177-1178 (fn MapMerge), winmap.c:1183-1192 (fn MapMerge), winmap.c:1195-1199 (fn MapMerge) | winmap_merge.rs:421-424 (fn win_map_merge) | architecture | ported |
| 7 | Restore the Invert attribute and free the scale terms | winmap.c:1180-1181 (fn MapMerge), winmap.c:1201-1202 (fn MapMerge) | -- | ceremony | n/a: `extract_linear_params` reads the entry without mutating it, and owned values are dropped |
| 8 | Replace the WinMap in the list with the MatrixMap, clear the invert flag, and return the index | winmap.c:1204-1213 (fn MapMerge) | winmap_merge.rs:425-426 (fn win_map_merge) | architecture | ported |
| 9 | Note that the all-unit-scale to ShiftMap conversion is deferred to the end, to avoid a loop with `ShiftMap::MapMerge` | winmap.c:1214-1223 (fn MapMerge) | winmap_merge.rs:464-467 (fn win_map_merge) | architecture | ported |
| 10 | Otherwise store the neighboring Mappings' classes, and whether a MatrixMap neighbor is square and diagonal with a value for every axis in the direction it is used | winmap.c:1224-1245 (fn MapMerge) | winmap_merge.rs:49-61 (fn is_mergeable), winmap_merge.rs:67-69 (fn is_square_diagonal) | architecture | ported |
| 11 | In series, merge the WinMap with its neighbors as far as the merging goes (`MergeSeries`), reducing the number of Mappings in the list | winmap.c:1246-1257 (fn MapMerge) | winmap_merge.rs:430-437 (fn win_map_merge), via winmap_merge.rs:507-635 (fn merge_series) | architecture | ported |
| 12 | Create the merged WinMap (`MergePair`: `WinWin`, `WinZoom`, `WinShift`, `WinUnit` or `WinDiagMat` by the neighbor's class) and get its terms as they are used | winmap.c:2340-2351 (fn MergeSeries), winmap.c:2073-2174 (fn MergePair) | winmap_merge.rs:544-563 (fn merge_series), winmap_merge.rs:840-897 (fn merge_linear_pair) | architecture | ported |
| 13 | Replace the first of the pair with it, annul the second, close the gap and note the merged WinMap's index as the result and the place to go on from | winmap.c:2408-2431 (fn MergeSeries) | winmap_merge.rs:605-609 (fn merge_series) | architecture | ported |
| 14 | If a neighbor is a parallel CmpMap, convert the WinMap into an equivalent parallel CmpMap and merge that instead | winmap.c:1259-1287 (fn MapMerge) | winmap_merge.rs:441-447 (fn win_map_merge) | architecture | ported |
| 15 | Take the nominated WinMap's effective scale and zero terms, and the CmpMap's two components | winmap.c:1288-1307 (fn MapMerge) | winmap_merge.rs:706-753 (fn try_distribute_into_parallel) | architecture | ported |
| 16 | Build one new WinMap per component from the matching slice of scale and zero terms | winmap.c:1308-1339 (fn MapMerge) | winmap_merge.rs:755-779 (fn try_distribute_into_parallel) | architecture | ported |
| 17 | Combine each component with its WinMap in series, and simplify both series CmpMaps | winmap.c:1340-1361 (fn MapMerge) | winmap_merge.rs:786-804 (fn try_distribute_into_parallel) | architecture | ported |
| 18 | Only proceed if at least one of them actually simplified | winmap.c:1362-1371 (fn MapMerge) | winmap_merge.rs:805-817 (fn try_distribute_into_parallel) | architecture | ported |
| 19 | Re-instate the component Invert attributes and free resources | winmap.c:1372-1393 (fn MapMerge) | -- | ceremony | n/a: nothing was mutated, so nothing is restored |
| 20 | Store the new parallel CmpMap over the merged pair | winmap.c:1394-1412 (fn MapMerge) | winmap_merge.rs:828-830 (fn try_distribute_into_parallel) | architecture | ported |
| 21 | If no direct merge, consider swapping the WinMap toward a Mapping it could merge with | winmap.c:1413-1436 (fn MapMerge) | winmap_merge.rs:453-461 (fn win_map_merge) | architecture | ported |
| 22 | Walk forward counting steps to the nearest mergeable target | winmap.c:1437-1473 (fn MapMerge) | winmap_merge.rs:917-930 (fn try_swap_strategy) | architecture | ported |
| 23 | Do the same walking backward | winmap.c:1474-1511 (fn MapMerge) | winmap_merge.rs:932-945 (fn try_swap_strategy) | architecture | ported |
| 24 | Choose the neighbor so the WinMap moves toward the nearer target | winmap.c:1512-1526 (fn MapMerge) | winmap_merge.rs:947-955 (fn try_swap_strategy) | architecture | ported |
| 25 | Swap the pair, unless the swap is refused, then merge them if possible | winmap.c:1527-1567 (fn MapMerge) | winmap_merge.rs:369-387 (fn swap_pair), winmap_merge.rs:961-979 (fn try_swap_strategy) | architecture | ported |
| 26 | With no target, swap speculatively with each neighbor in turn | winmap.c:1568-1613 (fn MapMerge) | winmap_merge.rs:986-1038 (fn try_speculative_swap) | architecture | ported |
| 27 | After a speculative swap, check whether the two neighbors can now merge with each other | winmap.c:1614-1656 (fn MapMerge) | winmap_merge.rs:1049-1086 (fn swap_is_worthwhile) | architecture | ported |
| 28 | Failing that, check whether either swapped Mapping simplifies on its own | winmap.c:1657-1670 (fn MapMerge) | winmap_merge.rs:1088-1095 (fn swap_is_worthwhile) | architecture | ported |
| 29 | Keep the swap only if it bought something, otherwise discard it | winmap.c:1671-1687 (fn MapMerge) | winmap_merge.rs:1019-1034 (fn try_speculative_swap) | architecture | ported |
| 30 | In parallel, a WinMap merges with a neighboring WinMap, ZoomMap or UnitMap | winmap.c:1693-1724 (fn MapMerge) | winmap_merge.rs:430-434 (fn win_map_merge), winmap_merge.rs:640-653 (fn merge_parallel) | architecture | ported |
| 31 | Create that merged Mapping | winmap.c:1725-1785 (fn MapMerge) | winmap_merge.rs:840-897 (fn merge_linear_pair) | architecture | ported |
| 32 | Store it over the pair, close the gap and return the first index | winmap.c:1786-1810 (fn MapMerge) | winmap_merge.rs:657-660 (fn merge_parallel) | architecture | ported |
| 33 | If nothing simplified, test whether every stored scale term is 1.0 by relative tolerance (`astEQUALREL`) | winmap.c:1817-1830 (fn MapMerge) | winmap_merge.rs:468 (fn win_map_merge) | architecture | ported |
| 34 | Take the effective shift terms as they are and construct the equivalent ShiftMap | winmap.c:1831-1852 (fn MapMerge) | winmap_merge.rs:470-471 (fn win_map_merge) | architecture | ported |
| 35 | Replace the WinMap with it, mark it forward, and return the index | winmap.c:1853-1861 (fn MapMerge) | winmap_merge.rs:472-473 (fn win_map_merge) | architecture | ported |
| 36 | Return the result | winmap.c:1865-1866 (fn MapMerge) | winmap_merge.rs:487 (fn win_map_merge) | ceremony | ported |
| 37 | `MergeSeries`: loop while the WinMap has a neighbor it can merge with, the lower one if both can (`MergeClass`: a WinMap, ZoomMap, ShiftMap, UnitMap or square diagonal MatrixMap with a value for every axis) | winmap.c:2306-2326 (fn MergeSeries), winmap.c:2054-2071 (fn MergeClass) | winmap_merge.rs:514-527 (fn merge_series), winmap_merge.rs:49-61 (fn is_mergeable) | architecture | ported |
| 38 | Only a WinMap or a ShiftMap adds to the shift terms; once one merger has been done, go on only while the last neighbor and the next are both of that kind | winmap.c:2327-2332 (fn MergeSeries) | winmap_merge.rs:529-534 (fn merge_series) | architecture | ported |
| 39 | Get the terms of the WinMap as it is used in the list | winmap.c:2333-2339 (fn MergeSeries) | winmap_merge.rs:536-542 (fn merge_series) | architecture | ported |
| 40 | Hold the uncertainty of each shift term as the sum of the absolute values of everything that went into it, each good to one unit in its last place; it is unknown, and the term left alone, once any term is undefined | winmap.c:2352-2373 (fn MergeSeries) | winmap_merge.rs:565-580 (fn merge_series) | architecture | ported |
| 41 | A neighbor applied after the WinMap scales the existing shift term and adds its own; everything that went into the term is scaled too, and the scaled term is a further rounded value unless the scale is one | winmap.c:2374-2391 (fn MergeSeries) | winmap_merge.rs:581-592 (fn merge_series) | architecture | ported |
| 42 | A neighbor applied before the WinMap adds its shift term scaled by the WinMap, a product of two values unless the scale is one | winmap.c:2392-2401 (fn MergeSeries) | winmap_merge.rs:593-599 (fn merge_series) | architecture | ported |
| 43 | A shift term that is exactly zero has no uncertainty: everything in it canceled exactly, or the pair were inverses | winmap.c:2402-2407 (fn MergeSeries) | winmap_merge.rs:600-602 (fn merge_series) | architecture | ported |
| 44 | Merging with a UnitMap gives a clone of the supplied WinMap, not a fresh one; any other merger gives a new WinMap used forward | winmap.c:2432-2441 (fn MergeSeries) | winmap_merge.rs:549-550 (fn merge_series), winmap_merge.rs:610-612 (fn merge_series) | architecture | ported |
| 45 | Set to zero each shift term of a fresh merged WinMap that is no larger than `DBL_EPSILON` times its uncertainty, unless that is unknown or has overflowed | winmap.c:2449-2464 (fn MergeSeries) | winmap_merge.rs:615-633 (fn merge_series) | architecture | ported |
| 46 | Return the index of the merged WinMap, or -1 | winmap.c:2468-2469 (fn MergeSeries) | winmap_merge.rs:634 (fn merge_series) | ceremony | ported |

## The lone WinMap has no reduction of its own

C gives WinMap no `Simplify` vtab slot, so a WinMap nominated on its own reaches
the same body as one in a run, and both reductions it can undergo are rows in the
table above. A zero-shift WinMap becomes a diagonal MatrixMap built from the
effective scale terms (row 4, `winmap_merge.rs:412-427 (fn win_map_merge)`), which then reduces on
through `matrixmap.c`'s own merge — to a ZoomMap when the scales are uniform, and
from there to a UnitMap when they are all 1.0. An all-unit-scale WinMap becomes a
ShiftMap holding the effective shifts (rows 33 to 35). Between them those two
cover every WinMap that reduces at all.

## Row 9 — the deferral is C's own design, not a port workaround

C explains at `winmap.c:1214-1223 (fn MapMerge)` why the WinMap-to-ShiftMap conversion cannot
happen in the replace-with-simpler part: `ShiftMap::MapMerge` turns a ShiftMap
straight back into a WinMap and relies on this function to do the work, so an
early conversion would ping-pong. C therefore does it last, only when nothing
else fired. The port keeps that position (`winmap_merge.rs:464-473 (fn win_map_merge)`), and the
oscillation break itself is the merge loop's `Frozen` mechanism rather than
anything in either class.

## Rows 4 and 33 — raw terms for the tests, effective terms for the result

Both predicates read the WinMap's *stored* terms, matching C testing
`oldwm->a` and `oldwm->b` directly, while the replacement is built from the
effective terms after the orientation is applied. Testing the effective terms
instead would fire on a different set of WinMaps.

## Row 27 — the swap is judged by what it unblocks

C's speculative swap is kept only if something can be simplified afterwards, and
it checks two different things in order: whether the two Mappings that were
separated by the WinMap can now merge with each other, and only then whether
either swapped Mapping simplifies on its own. `swap_is_worthwhile`
(`winmap_merge.rs:1041-1098 (fn swap_is_worthwhile)`) keeps both tests in that order.

## Rows 37 to 46 — a series is merged in one go, within its rounding

C merges a WinMap with a run of WinMaps and ShiftMaps before it stops, because a
shift that two large terms leave is the rounding error of their sum, which only
the terms that were added can measure. The uncertainty of each shift term is
carried over the whole run (rows 40 to 43) and a term of a WinMap made here that
is no larger than `DBL_EPSILON` times it is set to zero at the end (row 45). The
port's `merge_series` (`winmap_merge.rs:507-635 (fn merge_series)`) keeps the loop,
the uncertainty arithmetic and the final snap in C's order, and `merge_parallel`
(`winmap_merge.rs:640-661 (fn merge_parallel)`) is the plain pair merge C keeps for
the parallel case.

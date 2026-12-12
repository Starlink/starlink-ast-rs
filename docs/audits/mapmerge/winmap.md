# `MapMerge` audit — WinMap

C source: reference/starlink-ast/src/winmap.c
Rust: crates/starlink-ast/src/mappings/winmap.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 8a8f7e80
Extension points: classified

Uncited C steps:
- winmap.c:1087 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:1141 (fn MapMerge) — initialization to silence a compiler warning; the Rust locals are initialized where they are declared
- winmap.c:2273 (fn MergeSeries) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:2296 (fn MergeSeries) — initialization of the returned index; the Rust signature returns `Option<usize>`
- winmap.c:2299 (fn MergeSeries) — the global status check; errors travel in `AstResult`
- winmap.c:2302 (fn MergeSeries) — initialization of the loop state; the Rust locals are initialized where they are declared
- winmap.c:2444 (fn MergeSeries) — freeing the copies of the terms; owned values are dropped
- winmap.c:2467 (fn MergeSeries) — freeing the uncertainties; owned values are dropped
- winmap.c:2128 (fn MergePair) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:2131 (fn MergePair) — initialization of the returned pointer; the Rust returns `Option`
- winmap.c:2134 (fn MergePair) — the global status check; errors travel in `AstResult`
- winmap.c:2046 (fn MergeClass) — `Local Variables:` is the local-variable declaration block, not a step
- winmap.c:2050 (fn MergeClass) — the global status check; errors travel in `AstResult`
- winmap.c:2053 (fn MergeClass) — initialization of the returned class; `is_mergeable` returns a `bool`


C's body runs `winmap.c:1138-1868 (fn MapMerge)`, the longest `MapMerge` in the library. Six
parts: replace a zero-shift WinMap with a diagonal MatrixMap; merge with a run of
neighbors in series (`MergeSeries`, `winmap.c:2308-2471 (fn MergeSeries)`, rows 11
to 13 and 37 to 46); distribute the WinMap into a neighboring parallel CmpMap;
swap toward the nearest mergeable Mapping; merge with a neighbor in parallel;
and, only if nothing else fired, convert an all-unit-scale WinMap to a ShiftMap.

`WinMap::map_merge` (`winmap.rs:483-490 (fn map_merge)`) delegates to
`winmap_merge::win_map_merge` (`winmap_merge.rs:406-491 (fn win_map_merge)`), so Rust sites are in
`winmap_merge.rs` unless stated.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1, then check the global error status and bail out | winmap.c:1135-1139 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index, and errors travel in `AstResult` rather than an ambient status |
| 2 | Get the WinMap's axis count and a typed pointer to it | winmap.c:1146-1151 (fn MapMerge) | winmap_merge.rs:412-413 (fn win_map_merge) | architecture | ported |
| 3 | See if the WinMap can be replaced by something simpler, without reference to its neighbors | winmap.c:1152-1154 (fn MapMerge) | winmap_merge.rs:415-421 (fn win_map_merge) | architecture | ported |
| 4 | Test whether every shift term is exactly zero, using the raw stored terms | winmap.c:1155-1169 (fn MapMerge) | winmap_merge.rs:424 (fn win_map_merge) | architecture | ported |
| 5 | Temporarily set the WinMap's Invert attribute to the supplied value | winmap.c:1170-1178 (fn MapMerge) | winmap_merge.rs:413 (fn win_map_merge),421 (fn win_map_merge) | architecture | ported |
| 6 | Take the effective scale terms and, unless every one is undefined, build a diagonal MatrixMap from them | winmap.c:1179-1180 (fn MapMerge), winmap.c:1185-1194 (fn MapMerge), winmap.c:1197-1201 (fn MapMerge) | winmap_merge.rs:424-427 (fn win_map_merge) | architecture | ported |
| 7 | Restore the Invert attribute and free the scale terms | winmap.c:1182-1183 (fn MapMerge), winmap.c:1203-1204 (fn MapMerge) | -- | ceremony | n/a: `extract_linear_params` reads the entry without mutating it, and owned values are dropped |
| 8 | Replace the WinMap in the list with the MatrixMap, clear the invert flag, and return the index | winmap.c:1206-1215 (fn MapMerge) | winmap_merge.rs:428-429 (fn win_map_merge) | architecture | ported |
| 9 | Note that the all-unit-scale to ShiftMap conversion is deferred to the end, to avoid a loop with `ShiftMap::MapMerge` | winmap.c:1216-1225 (fn MapMerge) | winmap_merge.rs:467-470 (fn win_map_merge) | architecture | ported |
| 10 | Otherwise store the neighboring Mappings' classes, and whether a MatrixMap neighbor is square and diagonal with a value for every axis in the direction it is used | winmap.c:1226-1247 (fn MapMerge) | winmap_merge.rs:48-60 (fn is_mergeable), winmap_merge.rs:66-68 (fn is_square_diagonal) | architecture | ported |
| 11 | In series, merge the WinMap with its neighbors as far as the merging goes (`MergeSeries`), reducing the number of Mappings in the list | winmap.c:1248-1259 (fn MapMerge) | winmap_merge.rs:433-440 (fn win_map_merge), via winmap_merge.rs:510-638 (fn merge_series) | architecture | ported |
| 12 | Create the merged WinMap (`MergePair`: `WinWin`, `WinZoom`, `WinShift`, `WinUnit` or `WinDiagMat` by the neighbor's class) and get its terms as they are used | winmap.c:2342-2353 (fn MergeSeries), winmap.c:2075-2176 (fn MergePair) | winmap_merge.rs:547-566 (fn merge_series), winmap_merge.rs:843-900 (fn merge_linear_pair) | architecture | ported |
| 13 | Replace the first of the pair with it, annul the second, close the gap and note the merged WinMap's index as the result and the place to go on from | winmap.c:2410-2433 (fn MergeSeries) | winmap_merge.rs:608-612 (fn merge_series) | architecture | ported |
| 14 | If a neighbor is a parallel CmpMap, convert the WinMap into an equivalent parallel CmpMap and merge that instead | winmap.c:1261-1289 (fn MapMerge) | winmap_merge.rs:444-450 (fn win_map_merge) | architecture | ported |
| 15 | Take the nominated WinMap's effective scale and zero terms, and the CmpMap's two components | winmap.c:1290-1309 (fn MapMerge) | winmap_merge.rs:709-756 (fn try_distribute_into_parallel) | architecture | ported |
| 16 | Build one new WinMap per component from the matching slice of scale and zero terms | winmap.c:1310-1341 (fn MapMerge) | winmap_merge.rs:758-782 (fn try_distribute_into_parallel) | architecture | ported |
| 17 | Combine each component with its WinMap in series, and simplify both series CmpMaps | winmap.c:1342-1363 (fn MapMerge) | winmap_merge.rs:789-807 (fn try_distribute_into_parallel) | architecture | ported |
| 18 | Only proceed if at least one of them actually simplified | winmap.c:1364-1373 (fn MapMerge) | winmap_merge.rs:808-820 (fn try_distribute_into_parallel) | architecture | ported |
| 19 | Re-instate the component Invert attributes and free resources | winmap.c:1374-1395 (fn MapMerge) | -- | ceremony | n/a: nothing was mutated, so nothing is restored |
| 20 | Store the new parallel CmpMap over the merged pair | winmap.c:1396-1414 (fn MapMerge) | winmap_merge.rs:831-833 (fn try_distribute_into_parallel) | architecture | ported |
| 21 | If no direct merge, consider swapping the WinMap toward a Mapping it could merge with | winmap.c:1415-1438 (fn MapMerge) | winmap_merge.rs:456-464 (fn win_map_merge) | architecture | ported |
| 22 | Walk forward counting steps to the nearest mergeable target | winmap.c:1439-1475 (fn MapMerge) | winmap_merge.rs:920-933 (fn try_swap_strategy) | architecture | ported |
| 23 | Do the same walking backward | winmap.c:1476-1513 (fn MapMerge) | winmap_merge.rs:935-948 (fn try_swap_strategy) | architecture | ported |
| 24 | Choose the neighbor so the WinMap moves toward the nearer target | winmap.c:1514-1528 (fn MapMerge) | winmap_merge.rs:950-958 (fn try_swap_strategy) | architecture | ported |
| 25 | Swap the pair, unless the swap is refused, then merge them if possible | winmap.c:1529-1569 (fn MapMerge) | winmap_merge.rs:372-390 (fn swap_pair), winmap_merge.rs:964-982 (fn try_swap_strategy) | architecture | ported |
| 26 | With no target, swap speculatively with each neighbor in turn | winmap.c:1570-1615 (fn MapMerge) | winmap_merge.rs:989-1041 (fn try_speculative_swap) | architecture | ported |
| 27 | After a speculative swap, check whether the two neighbors can now merge with each other | winmap.c:1616-1658 (fn MapMerge) | winmap_merge.rs:1052-1089 (fn swap_is_worthwhile) | architecture | ported |
| 28 | Failing that, check whether either swapped Mapping simplifies on its own | winmap.c:1659-1672 (fn MapMerge) | winmap_merge.rs:1091-1098 (fn swap_is_worthwhile) | architecture | ported |
| 29 | Keep the swap only if it bought something, otherwise discard it | winmap.c:1673-1689 (fn MapMerge) | winmap_merge.rs:1022-1037 (fn try_speculative_swap) | architecture | ported |
| 30 | In parallel, a WinMap merges with a neighboring WinMap, ZoomMap or UnitMap | winmap.c:1695-1726 (fn MapMerge) | winmap_merge.rs:433-437 (fn win_map_merge), winmap_merge.rs:643-656 (fn merge_parallel) | architecture | ported |
| 31 | Create that merged Mapping | winmap.c:1727-1787 (fn MapMerge) | winmap_merge.rs:843-900 (fn merge_linear_pair) | architecture | ported |
| 32 | Store it over the pair, close the gap and return the first index | winmap.c:1788-1812 (fn MapMerge) | winmap_merge.rs:660-663 (fn merge_parallel) | architecture | ported |
| 33 | If nothing simplified, test whether every stored scale term is 1.0 by relative tolerance (`astEQUALREL`) | winmap.c:1819-1832 (fn MapMerge) | winmap_merge.rs:471 (fn win_map_merge) | architecture | ported |
| 34 | Take the effective shift terms as they are and construct the equivalent ShiftMap | winmap.c:1833-1854 (fn MapMerge) | winmap_merge.rs:473-474 (fn win_map_merge) | architecture | ported |
| 35 | Replace the WinMap with it, mark it forward, and return the index | winmap.c:1855-1863 (fn MapMerge) | winmap_merge.rs:475-476 (fn win_map_merge) | architecture | ported |
| 36 | Return the result | winmap.c:1867-1868 (fn MapMerge) | winmap_merge.rs:490 (fn win_map_merge) | ceremony | ported |
| 37 | `MergeSeries`: loop while the WinMap has a neighbor it can merge with, the lower one if both can (`MergeClass`: a WinMap, ZoomMap, ShiftMap, UnitMap or square diagonal MatrixMap with a value for every axis) | winmap.c:2308-2328 (fn MergeSeries), winmap.c:2056-2073 (fn MergeClass) | winmap_merge.rs:517-530 (fn merge_series), winmap_merge.rs:48-60 (fn is_mergeable) | architecture | ported |
| 38 | Only a WinMap or a ShiftMap adds to the shift terms; once one merger has been done, go on only while the last neighbor and the next are both of that kind | winmap.c:2329-2334 (fn MergeSeries) | winmap_merge.rs:532-537 (fn merge_series) | architecture | ported |
| 39 | Get the terms of the WinMap as it is used in the list | winmap.c:2335-2341 (fn MergeSeries) | winmap_merge.rs:539-545 (fn merge_series) | architecture | ported |
| 40 | Hold the uncertainty of each shift term as the sum of the absolute values of everything that went into it, each good to one unit in its last place; it is unknown, and the term left alone, once any term is undefined | winmap.c:2354-2375 (fn MergeSeries) | winmap_merge.rs:568-583 (fn merge_series) | architecture | ported |
| 41 | A neighbor applied after the WinMap scales the existing shift term and adds its own; everything that went into the term is scaled too, and the scaled term is a further rounded value unless the scale is one | winmap.c:2376-2393 (fn MergeSeries) | winmap_merge.rs:584-595 (fn merge_series) | architecture | ported |
| 42 | A neighbor applied before the WinMap adds its shift term scaled by the WinMap, a product of two values unless the scale is one | winmap.c:2394-2403 (fn MergeSeries) | winmap_merge.rs:596-602 (fn merge_series) | architecture | ported |
| 43 | A shift term that is exactly zero has no uncertainty: everything in it canceled exactly, or the pair were inverses | winmap.c:2404-2409 (fn MergeSeries) | winmap_merge.rs:603-605 (fn merge_series) | architecture | ported |
| 44 | Merging with a UnitMap gives a clone of the supplied WinMap, not a fresh one; any other merger gives a new WinMap used forward | winmap.c:2434-2443 (fn MergeSeries) | winmap_merge.rs:552-553 (fn merge_series), winmap_merge.rs:613-615 (fn merge_series) | architecture | ported |
| 45 | Set to zero each shift term of a fresh merged WinMap that is no larger than `DBL_EPSILON` times its uncertainty, unless that is unknown or has overflowed | winmap.c:2451-2466 (fn MergeSeries) | winmap_merge.rs:618-636 (fn merge_series) | architecture | ported |
| 46 | Return the index of the merged WinMap, or -1 | winmap.c:2470-2471 (fn MergeSeries) | winmap_merge.rs:637 (fn merge_series) | ceremony | ported |

## The lone WinMap has no reduction of its own

C gives WinMap no `Simplify` vtab slot, so a WinMap nominated on its own reaches
the same body as one in a run, and both reductions it can undergo are rows in the
table above. A zero-shift WinMap becomes a diagonal MatrixMap built from the
effective scale terms (row 4, `winmap_merge.rs:415-430 (fn win_map_merge)`), which then reduces on
through `matrixmap.c`'s own merge — to a ZoomMap when the scales are uniform, and
from there to a UnitMap when they are all 1.0. An all-unit-scale WinMap becomes a
ShiftMap holding the effective shifts (rows 33 to 35). Between them those two
cover every WinMap that reduces at all.

## Row 9 — the deferral is C's own design, not a port workaround

C explains at `winmap.c:1216-1225 (fn MapMerge)` why the WinMap-to-ShiftMap conversion cannot
happen in the replace-with-simpler part: `ShiftMap::MapMerge` turns a ShiftMap
straight back into a WinMap and relies on this function to do the work, so an
early conversion would ping-pong. C therefore does it last, only when nothing
else fired. The port keeps that position (`winmap_merge.rs:467-476 (fn win_map_merge)`), and the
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
(`winmap_merge.rs:1044-1101 (fn swap_is_worthwhile)`) keeps both tests in that order.

## Rows 37 to 46 — a series is merged in one go, within its rounding

C merges a WinMap with a run of WinMaps and ShiftMaps before it stops, because a
shift that two large terms leave is the rounding error of their sum, which only
the terms that were added can measure. The uncertainty of each shift term is
carried over the whole run (rows 40 to 43) and a term of a WinMap made here that
is no larger than `DBL_EPSILON` times it is set to zero at the end (row 45). The
port's `merge_series` (`winmap_merge.rs:510-638 (fn merge_series)`) keeps the loop,
the uncertainty arithmetic and the final snap in C's order, and `merge_parallel`
(`winmap_merge.rs:643-664 (fn merge_parallel)`) is the plain pair merge C keeps for
the parallel case.

# `MapMerge` audit — IntraMap

C source: reference/starlink-ast/src/intramap.c
Rust: crates/starlink-ast/src/mappings/intramap.rs
Audited: 2026-10-08 against pin 3b9dc639
Citations: verified against pin 591b351c
Extension points: classified

Uncited C steps:
- intramap.c:1495 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- intramap.c:1517 (fn MapMerge) — fetching the thread-specific globals, which hold the registered functions; the Rust IntraMap holds its transformation itself

C's body runs `intramap.c:1511-1632 (fn MapMerge)`: in series, merge this
IntraMap with the next Mapping when that is an IntraMap of the same
transformation function and IntraFlag, the pair keeps the number of
coordinates, and the function's flags say the direction pair is the
identity (SIMPFI for forward then inverse, SIMPIF for inverse then forward);
the pair becomes a UnitMap.

`IntraMap::map_merge` (`intramap.rs:626-663 (fn map_merge)`) is the whole of it.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result | intramap.c:1511-1512 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status | intramap.c:1514-1515 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Further initialization | intramap.c:1520-1523 (fn MapMerge) | -- | ceremony | n/a: the Rust locals are initialized where they are declared |
| 4 | Only IntraMaps in series, merging the nominated IntraMap with the Mapping that follows it | intramap.c:1525-1528 (fn MapMerge) | intramap.rs:632-634 (fn map_merge) | architecture | ported |
| 5 | Obtain the indices of the two potential IntraMaps and a pointer to the first | intramap.c:1530-1534 (fn MapMerge) | intramap.rs:635-637 (fn map_merge) | architecture | ported |
| 6 | Determine if the second Mapping is an IntraMap and obtain a pointer to it | intramap.c:1536-1542 (fn MapMerge) | intramap.rs:638 (fn map_merge) | architecture | ported |
| 7 | Check that the two IntraMaps use the same transformation function and IntraFlag | intramap.c:1544-1548 (fn MapMerge) | intramap.rs:639-644 (fn map_merge) | architecture | ported |
| 8 | Determine the number of input coordinates of the first IntraMap in the requested orientation | intramap.c:1550-1561 (fn MapMerge) | intramap.rs:647 (fn map_merge) | architecture | ported |
| 9 | Similarly, the number of output coordinates of the second | intramap.c:1563-1572 (fn MapMerge) | intramap.rs:648 (fn map_merge) | architecture | ported |
| 10 | Check that applying the two IntraMaps preserves the number of coordinates | intramap.c:1574-1576 (fn MapMerge) | intramap.rs:649-651 (fn map_merge) | architecture | ported |
| 11 | Forward then inverse can be simplified with SIMPFI, inverse then forward with SIMPIF | intramap.c:1578-1592 (fn MapMerge) | intramap.rs:652-660 (fn map_merge) | architecture | ported |
| 12 | If the two IntraMaps can be simplified, create a UnitMap to replace them | intramap.c:1594-1607 (fn MapMerge) | intramap.rs:661 (fn map_merge) | architecture | ported |
| 13 | Close the gap, clear the vacated elements and decrement the Mapping count | intramap.c:1609-1622 (fn MapMerge) | -- | ceremony | n/a: `MergeCtx::replace_pair_with` keeps the list compact itself |
| 14 | Return the index of the first modified element | intramap.c:1623 (fn MapMerge) | intramap.rs:662 (fn map_merge) | ceremony | ported |
| 15 | If an error occurred, clear the returned result | intramap.c:1628-1629 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`; a merge cannot fail part-way |
| 16 | Return the result | intramap.c:1631-1632 (fn MapMerge) | intramap.rs:662 (fn map_merge) | ceremony | ported |

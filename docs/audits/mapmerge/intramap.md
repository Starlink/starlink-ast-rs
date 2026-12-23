# `MapMerge` audit — IntraMap

C source: reference/starlink-ast/src/intramap.c
Rust: crates/starlink-ast/src/mappings/intramap.rs
Audited: 2026-10-08 against pin 3b9dc639
Citations: verified against pin f814383a
Extension points: classified

Uncited C steps:
- intramap.c:1491 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- intramap.c:1513 (fn MapMerge) — fetching the thread-specific globals, which hold the registered functions; the Rust IntraMap holds its transformation itself

C's body runs `intramap.c:1507-1628 (fn MapMerge)`: in series, merge this
IntraMap with the next Mapping when that is an IntraMap of the same
transformation function and IntraFlag, the pair keeps the number of
coordinates, and the function's flags say the direction pair is the
identity (SIMPFI for forward then inverse, SIMPIF for inverse then forward);
the pair becomes a UnitMap.

`IntraMap::map_merge` (`intramap.rs:625-662 (fn map_merge)`) is the whole of it.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result | intramap.c:1507-1508 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status | intramap.c:1510-1511 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Further initialization | intramap.c:1516-1519 (fn MapMerge) | -- | ceremony | n/a: the Rust locals are initialized where they are declared |
| 4 | Only IntraMaps in series, merging the nominated IntraMap with the Mapping that follows it | intramap.c:1521-1524 (fn MapMerge) | intramap.rs:631-633 (fn map_merge) | architecture | ported |
| 5 | Obtain the indices of the two potential IntraMaps and a pointer to the first | intramap.c:1526-1530 (fn MapMerge) | intramap.rs:634-636 (fn map_merge) | architecture | ported |
| 6 | Determine if the second Mapping is an IntraMap and obtain a pointer to it | intramap.c:1532-1538 (fn MapMerge) | intramap.rs:637 (fn map_merge) | architecture | ported |
| 7 | Check that the two IntraMaps use the same transformation function and IntraFlag | intramap.c:1540-1544 (fn MapMerge) | intramap.rs:638-643 (fn map_merge) | architecture | ported |
| 8 | Determine the number of input coordinates of the first IntraMap in the requested orientation | intramap.c:1546-1557 (fn MapMerge) | intramap.rs:646 (fn map_merge) | architecture | ported |
| 9 | Similarly, the number of output coordinates of the second | intramap.c:1559-1568 (fn MapMerge) | intramap.rs:647 (fn map_merge) | architecture | ported |
| 10 | Check that applying the two IntraMaps preserves the number of coordinates | intramap.c:1570-1572 (fn MapMerge) | intramap.rs:648-650 (fn map_merge) | architecture | ported |
| 11 | Forward then inverse can be simplified with SIMPFI, inverse then forward with SIMPIF | intramap.c:1574-1588 (fn MapMerge) | intramap.rs:651-659 (fn map_merge) | architecture | ported |
| 12 | If the two IntraMaps can be simplified, create a UnitMap to replace them | intramap.c:1590-1603 (fn MapMerge) | intramap.rs:660 (fn map_merge) | architecture | ported |
| 13 | Close the gap, clear the vacated elements and decrement the Mapping count | intramap.c:1605-1618 (fn MapMerge) | -- | ceremony | n/a: `MergeCtx::replace_pair_with` keeps the list compact itself |
| 14 | Return the index of the first modified element | intramap.c:1619 (fn MapMerge) | intramap.rs:661 (fn map_merge) | ceremony | ported |
| 15 | If an error occurred, clear the returned result | intramap.c:1624-1625 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`; a merge cannot fail part-way |
| 16 | Return the result | intramap.c:1627-1628 (fn MapMerge) | intramap.rs:661 (fn map_merge) | ceremony | ported |

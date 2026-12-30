# `MapMerge` audit — XphMap

C source: reference/starlink-ast/src/xphmap.c
Rust: crates/starlink-ast/src/mappings/xphmap.rs
Audited: 2026-10-07 against pin 3b9dc639
Citations: verified against pin 77e916f2
Extension points: classified

Uncited C steps:
- xphmap.c:939 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- xphmap.c:956-958 (fn MapMerge) — a note that an HPX12 XphMap is not a UnitMap, which explains why there is no step replacing one; the Rust method's doc carries it

C's body runs `xphmap.c:950-1043 (fn MapMerge)`: in series only, find an
XphMap next to this one, the previous Mapping first, and replace the pair
with a 2-D UnitMap when, in the orientations the merge list gives them, they
are equal and opposite.

`XphMap::map_merge` (`xphmap.rs:555-585 (fn map_merge)`) is the whole of it;
no neighbor's `try_merge` is involved.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result | xphmap.c:950-951 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status | xphmap.c:953-954 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Handle the case where the Mappings are connected in series | xphmap.c:960-963 (fn MapMerge) | xphmap.rs:561-563 (fn map_merge) | architecture | ported |
| 4 | Look for an adjacent XphMap, the previous Mapping first | xphmap.c:965-983 (fn MapMerge) | xphmap.rs:564-571 (fn map_merge) | architecture | ported |
| 5 | If one was found, check to see if the two adjacent XphMaps cancel out | xphmap.c:985-986 (fn MapMerge) | xphmap.rs:565-571 (fn map_merge) | architecture | ported |
| 6 | Ensure they have the required Invert flags | xphmap.c:988-993 (fn MapMerge) | xphmap.rs:572-577 (fn map_merge) | architecture | ported |
| 7 | They cancel out if they are equal and opposite: invert one and compare them for equality | xphmap.c:995-999 (fn MapMerge) | xphmap.rs:578-582 (fn map_merge) | architecture | ported |
| 8 | Reinstate the original Invert flags | xphmap.c:1001-1003 (fn MapMerge) | -- | ceremony | n/a: the comparison works on oriented copies, so the merge list's Mappings are never mutated |
| 9 | Replace the two XphMaps with a UnitMap if they cancel | xphmap.c:1005-1018 (fn MapMerge) | xphmap.rs:580 (fn map_merge) | architecture | ported |
| 10 | Close the gap, clear the vacated elements and decrement the Mapping count | xphmap.c:1020-1033 (fn MapMerge) | -- | ceremony | n/a: `MergeCtx::replace_pair_with` keeps the list compact itself |
| 11 | Return the index of the first modified element | xphmap.c:1034 (fn MapMerge) | xphmap.rs:584 (fn map_merge) | ceremony | ported |
| 12 | If an error occurred, clear the returned result | xphmap.c:1039-1040 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`; a merge cannot fail part-way |
| 13 | Return the result | xphmap.c:1042-1043 (fn MapMerge) | xphmap.rs:584 (fn map_merge) | ceremony | ported |

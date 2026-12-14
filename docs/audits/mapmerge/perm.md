# `MapMerge` audit — PermMap

C source: reference/starlink-ast/src/permmap.c
Rust: crates/starlink-ast/src/mappings/perm.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin a58d9e63
Extension points: classified

Uncited C steps:
- permmap.c:909 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- permmap.c:953 (fn MapMerge) — clears C's own sentinels, a null replacement Mapping and empty permutation and constant arrays; the Rust locals are initialized where they are declared

C's body runs `permmap.c:947-1492 (fn MapMerge)`. It brackets a whole run of adjacent PermMaps
and UnitMaps, composes their permutations and constants into one replacement, and
replaces the run in a single step. Series and parallel are separate
accumulations of the same shape, sharing the tail that decides whether anything
was actually simplified.

`PermMap::map_merge` (`perm.rs:715-722 (fn map_merge)`) delegates to `simplify::perm_map_merge`
(`mappings/simplify.rs:1258-1276 (fn perm_map_merge)`), which brackets the run of PermMaps and UnitMaps
on both sides of the nominated PermMap and hands it to `PermMap::c_map_merge`
(`perm.rs:247-426 (fn c_map_merge)`), a port of C's body.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | permmap.c:947-948 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | permmap.c:950-951 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | In series, search adjacent lower-numbered Mappings until one is neither a PermMap nor a UnitMap | permmap.c:959-975 (fn MapMerge) | mappings/simplify.rs:1264-1268 (fn perm_map_merge) | architecture | ported |
| 4 | Search adjacent higher-numbered Mappings the same way | permmap.c:976-986 (fn MapMerge) | mappings/simplify.rs:1269-1272 (fn perm_map_merge) | architecture | ported |
| 5 | Take the first Mapping found and how its Invert attribute is applied | permmap.c:987-991 (fn MapMerge) | perm.rs:256-263 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 6 | Use it to fix the replacement's input coordinate count | permmap.c:992-1000 (fn MapMerge) | perm.rs:289-290 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 7 | Repeat for the last Mapping found to fix the output coordinate count | permmap.c:1001-1010 (fn MapMerge) | perm.rs:289-290 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 8 | Allocate the replacement's input and output permutation arrays and its constants list | permmap.c:1011-1020 (fn MapMerge) | perm.rs:297 (fn c_map_merge),315-316 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 9 | Loop twice, building the forward and then the inverse permutation array | permmap.c:1021-1032 (fn MapMerge) | perm.rs:317-319 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 10 | Set the scan limits so the run is walked forward or in reverse as the direction requires | permmap.c:1033-1038 (fn MapMerge) | perm.rs:321-325 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 11 | Walk the run, taking each Mapping and the Invert value to apply, inverted for the reverse pass | permmap.c:1039-1051 (fn MapMerge) | perm.rs:326-327 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 12 | For a PermMap take the relevant permutation array; for a UnitMap treat it as the identity | permmap.c:1052-1061 (fn MapMerge) | perm.rs:266-277 (fn perm_of), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 13 | Obtain each Mapping's effective output count for the direction being built | permmap.c:1062-1075 (fn MapMerge) | perm.rs:328-329 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 14 | Accumulate the current Mapping's effect into the running permutation array | permmap.c:1076-1088 (fn MapMerge) | perm.rs:331-334 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 15 | Take the current Mapping's permuting effect, allowing for a NULL permutation array | permmap.c:1089-1093 (fn MapMerge) | perm.rs:279-288 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 16 | Accumulate a permuted index that lands on a valid output | permmap.c:1094-1099 (fn MapMerge) | perm.rs:335-337 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 17 | Otherwise decide whether the index means a bad value or a constant | permmap.c:1100-1110 (fn MapMerge) | perm.rs:300-304 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 18 | Mark a bad result in the accumulated array with -1 | permmap.c:1111-1116 (fn MapMerge) | perm.rs:305-306 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 19 | Append an unseen constant to the constants list | permmap.c:1117-1125 (fn MapMerge) | perm.rs:308-311 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 20 | Store a negative reference to that constant in the accumulated array | permmap.c:1126-1141 (fn MapMerge) | perm.rs:312 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 21 | In parallel, take the nominated PermMap and how its Invert attribute is applied | permmap.c:1142-1151 (fn MapMerge) | perm.rs:256-263 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 22 | Initialize the replacement's coordinate counts from it | permmap.c:1152-1162 (fn MapMerge) | perm.rs:291-295 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 23 | Search both directions for adjacent PermMaps and UnitMaps, accumulating their effective coordinate counts | permmap.c:1163-1209 (fn MapMerge) | mappings/simplify.rs:1264-1272 (fn perm_map_merge) | architecture | ported |
| 24 | Allocate the replacement arrays and constants list, then build both directions as in series | permmap.c:1210-1339 (fn MapMerge) | perm.rs:343-356 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 25 | Accumulate each Mapping's input and output coordinate offsets across the run | permmap.c:1330-1339 (fn MapMerge) | perm.rs:357-358 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 26 | Inspect the accumulated `inperm` to decide whether the replacement needs to store it | permmap.c:1340-1356 (fn MapMerge) | perm.rs:381 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 27 | Convert -1 entries back to non-existent positive indices meaning bad values | permmap.c:1357-1366 (fn MapMerge) | perm.rs:371-380 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 28 | Do the same for `outperm` | permmap.c:1367-1380 (fn MapMerge) | perm.rs:382 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 29 | Count how many adjacent Mappings the merge eliminates | permmap.c:1381-1384 (fn MapMerge) | perm.rs:383 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 30 | Decide whether the replacement PermMap reduces further to a UnitMap | permmap.c:1385-1391 (fn MapMerge) | perm.rs:384 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 31 | Determine whether any simplification actually happened, so a no-op is not reported as one | permmap.c:1392-1403 (fn MapMerge) | perm.rs:394 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 32 | Treat a single initial PermMap with its Invert flag set as simplified | permmap.c:1404-1414 (fn MapMerge) | perm.rs:395-399 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 33 | Failing that, compare the original and replacement `inperm` arrays in detail | permmap.c:1415-1425 (fn MapMerge) | perm.rs:402 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 34 | Compare the `outperm` arrays likewise | permmap.c:1426-1434 (fn MapMerge) | perm.rs:405 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 35 | Do nothing more unless something simplified | permmap.c:1435-1437 (fn MapMerge) | perm.rs:407-409 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 36 | If the run collapses to a UnitMap, create that | permmap.c:1438-1442 (fn MapMerge) | perm.rs:410-412 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 37 | Otherwise create the replacement PermMap, passing NULL for every argument that can be omitted | permmap.c:1443-1451 (fn MapMerge) | perm.rs:413-425 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 38 | Annul the replaced pointers, insert the new one with a cleared invert flag, close the gap and return the first index | permmap.c:1452-1482 (fn MapMerge) | mappings/simplify.rs:1274-1275 (fn perm_map_merge) | architecture | ported |
| 39 | Free the workspace arrays | permmap.c:1483-1487 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 40 | Clear the returned value if an error occurred | permmap.c:1488-1490 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 41 | Return the result | permmap.c:1491-1492 (fn MapMerge) | mappings/simplify.rs:1275 (fn perm_map_merge) | ceremony | ported |

## A run at once

C brackets the entire run of adjacent PermMaps and UnitMaps and composes it in
one pass, and the port does the same. An earlier port composed pairwise through
`default_map_merge` and `PermMap::try_merge`, which only looks at the entry
after the nominated one, so a UnitMap to the left of a PermMap in parallel was
never merged with it; and its parallel branch offset every index, where C makes
bad an index outside the coordinates of the Mapping that gives it
(`permmap.c:1289 (fn MapMerge)`). Both showed in documents of the YamlChan write oracle that the
port read back differently from C.

A nominated PermMap merges with nothing but PermMaps and UnitMaps: C merges or
swaps a PermMap with a MatrixMap, WinMap or WcsMap from that class's own
`MapMerge`.

## Rows 31 to 35 — the canonical form is a simplification in its own right

C reports a simplification even when no neighbor merged, if the nominated
PermMap's stored form is not canonical: a redundant stored permutation array is
dropped, a set Invert flag is cleared, or the whole thing collapses to a UnitMap.
The direction is the list's, `(*invert_list)[where]`: a list element is stored
forward, so a PermMap applied inverted carries the inversion in the flag beside
it.

## The CmpMap swap does not live here

`permmap.c` never mentions `CmpMap`: the swap of a parallel CmpMap in front of an
adjacent PermMap is run from the CmpMap's own `MapMerge` (`cmpmap.c:2043-2368 (fn MapMerge)`),
so a nominated PermMap never attempts it. The port matches, with the branch in
`cmp_map_merge`. It is audited as rows 31 to 40 of `cmpmap.md`.

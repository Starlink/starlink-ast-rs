# `MapMerge` audit — PermMap

C source: reference/starlink-ast/src/permmap.c
Rust: crates/starlink-ast/src/mappings/perm.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 591b351c
Extension points: classified

Uncited C steps:
- permmap.c:911 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- permmap.c:955 (fn MapMerge) — clears C's own sentinels, a null replacement Mapping and empty permutation and constant arrays; the Rust locals are initialized where they are declared

C's body runs `permmap.c:949-1494 (fn MapMerge)`. It brackets a whole run of adjacent PermMaps
and UnitMaps, composes their permutations and constants into one replacement, and
replaces the run in a single step. Series and parallel are separate
accumulations of the same shape, sharing the tail that decides whether anything
was actually simplified.

`PermMap::map_merge` (`perm.rs:689-696 (fn map_merge)`) delegates to `simplify::perm_map_merge`
(`mappings/simplify.rs:1258-1276 (fn perm_map_merge)`), which brackets the run of PermMaps and UnitMaps
on both sides of the nominated PermMap and hands it to `PermMap::c_map_merge`
(`perm.rs:248-427 (fn c_map_merge)`), a port of C's body.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | permmap.c:949-950 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | permmap.c:952-953 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | In series, search adjacent lower-numbered Mappings until one is neither a PermMap nor a UnitMap | permmap.c:961-977 (fn MapMerge) | mappings/simplify.rs:1264-1268 (fn perm_map_merge) | architecture | ported |
| 4 | Search adjacent higher-numbered Mappings the same way | permmap.c:978-988 (fn MapMerge) | mappings/simplify.rs:1269-1272 (fn perm_map_merge) | architecture | ported |
| 5 | Take the first Mapping found and how its Invert attribute is applied | permmap.c:989-993 (fn MapMerge) | perm.rs:257-264 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 6 | Use it to fix the replacement's input coordinate count | permmap.c:994-1002 (fn MapMerge) | perm.rs:290-291 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 7 | Repeat for the last Mapping found to fix the output coordinate count | permmap.c:1003-1012 (fn MapMerge) | perm.rs:290-291 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 8 | Allocate the replacement's input and output permutation arrays and its constants list | permmap.c:1013-1022 (fn MapMerge) | perm.rs:298 (fn c_map_merge),316-317 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 9 | Loop twice, building the forward and then the inverse permutation array | permmap.c:1023-1034 (fn MapMerge) | perm.rs:318-320 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 10 | Set the scan limits so the run is walked forward or in reverse as the direction requires | permmap.c:1035-1040 (fn MapMerge) | perm.rs:322-326 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 11 | Walk the run, taking each Mapping and the Invert value to apply, inverted for the reverse pass | permmap.c:1041-1053 (fn MapMerge) | perm.rs:327-328 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 12 | For a PermMap take the relevant permutation array; for a UnitMap treat it as the identity | permmap.c:1054-1063 (fn MapMerge) | perm.rs:267-278 (fn perm_of), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 13 | Obtain each Mapping's effective output count for the direction being built | permmap.c:1064-1077 (fn MapMerge) | perm.rs:329-330 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 14 | Accumulate the current Mapping's effect into the running permutation array | permmap.c:1078-1090 (fn MapMerge) | perm.rs:332-335 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 15 | Take the current Mapping's permuting effect, allowing for a NULL permutation array | permmap.c:1091-1095 (fn MapMerge) | perm.rs:280-289 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 16 | Accumulate a permuted index that lands on a valid output | permmap.c:1096-1101 (fn MapMerge) | perm.rs:336-338 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 17 | Otherwise decide whether the index means a bad value or a constant | permmap.c:1102-1112 (fn MapMerge) | perm.rs:301-305 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 18 | Mark a bad result in the accumulated array with -1 | permmap.c:1113-1118 (fn MapMerge) | perm.rs:306-307 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 19 | Append an unseen constant to the constants list | permmap.c:1119-1127 (fn MapMerge) | perm.rs:309-312 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 20 | Store a negative reference to that constant in the accumulated array | permmap.c:1128-1143 (fn MapMerge) | perm.rs:313 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 21 | In parallel, take the nominated PermMap and how its Invert attribute is applied | permmap.c:1144-1153 (fn MapMerge) | perm.rs:257-264 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 22 | Initialize the replacement's coordinate counts from it | permmap.c:1154-1164 (fn MapMerge) | perm.rs:292-296 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 23 | Search both directions for adjacent PermMaps and UnitMaps, accumulating their effective coordinate counts | permmap.c:1165-1211 (fn MapMerge) | mappings/simplify.rs:1264-1272 (fn perm_map_merge) | architecture | ported |
| 24 | Allocate the replacement arrays and constants list, then build both directions as in series | permmap.c:1212-1341 (fn MapMerge) | perm.rs:344-357 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 25 | Accumulate each Mapping's input and output coordinate offsets across the run | permmap.c:1332-1341 (fn MapMerge) | perm.rs:358-359 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 26 | Inspect the accumulated `inperm` to decide whether the replacement needs to store it | permmap.c:1342-1358 (fn MapMerge) | perm.rs:382 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 27 | Convert -1 entries back to non-existent positive indices meaning bad values | permmap.c:1359-1368 (fn MapMerge) | perm.rs:372-381 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 28 | Do the same for `outperm` | permmap.c:1369-1382 (fn MapMerge) | perm.rs:383 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 29 | Count how many adjacent Mappings the merge eliminates | permmap.c:1383-1386 (fn MapMerge) | perm.rs:384 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 30 | Decide whether the replacement PermMap reduces further to a UnitMap | permmap.c:1387-1393 (fn MapMerge) | perm.rs:385 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 31 | Determine whether any simplification actually happened, so a no-op is not reported as one | permmap.c:1394-1405 (fn MapMerge) | perm.rs:395 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 32 | Treat a single initial PermMap with its Invert flag set as simplified | permmap.c:1406-1416 (fn MapMerge) | perm.rs:396-400 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 33 | Failing that, compare the original and replacement `inperm` arrays in detail | permmap.c:1417-1427 (fn MapMerge) | perm.rs:403 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 34 | Compare the `outperm` arrays likewise | permmap.c:1428-1436 (fn MapMerge) | perm.rs:406 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 35 | Do nothing more unless something simplified | permmap.c:1437-1439 (fn MapMerge) | perm.rs:408-410 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 36 | If the run collapses to a UnitMap, create that | permmap.c:1440-1444 (fn MapMerge) | perm.rs:411-413 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 37 | Otherwise create the replacement PermMap, passing NULL for every argument that can be omitted | permmap.c:1445-1453 (fn MapMerge) | perm.rs:414-426 (fn c_map_merge), via mappings/simplify.rs:1273 (fn perm_map_merge) | architecture | ported |
| 38 | Annul the replaced pointers, insert the new one with a cleared invert flag, close the gap and return the first index | permmap.c:1454-1484 (fn MapMerge) | mappings/simplify.rs:1274-1275 (fn perm_map_merge) | architecture | ported |
| 39 | Free the workspace arrays | permmap.c:1485-1489 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 40 | Clear the returned value if an error occurred | permmap.c:1490-1492 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 41 | Return the result | permmap.c:1493-1494 (fn MapMerge) | mappings/simplify.rs:1275 (fn perm_map_merge) | ceremony | ported |

## A run at once

C brackets the entire run of adjacent PermMaps and UnitMaps and composes it in
one pass, and the port does the same. An earlier port composed pairwise through
`default_map_merge` and `PermMap::try_merge`, which only looks at the entry
after the nominated one, so a UnitMap to the left of a PermMap in parallel was
never merged with it; and its parallel branch offset every index, where C makes
bad an index outside the coordinates of the Mapping that gives it
(`permmap.c:1291 (fn MapMerge)`). Both showed in documents of the YamlChan write oracle that the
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
adjacent PermMap is run from the CmpMap's own `MapMerge` (`cmpmap.c:2048-2378 (fn MapMerge)`),
so a nominated PermMap never attempts it. The port matches, with the branch in
`cmp_map_merge`. It is audited as rows 31 to 40 of `cmpmap.md`.

# `MapMerge` audit — ShiftMap

C source: reference/starlink-ast/src/shiftmap.c
Rust: crates/starlink-ast/src/mappings/shift.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin f0b825e2
Extension points: classified

Uncited C steps:
- shiftmap.c:662 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's whole body is a conversion to WinMap and back, so every merge rule a
ShiftMap participates in lives in `winmap.c`'s `MapMerge` and is audited in
`winmap.md`.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned index to -1 | shiftmap.c:674-675 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | shiftmap.c:677-678 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | A ShiftMap is equivalent to a WinMap with unit scaling; create a WinMap with undefined corners | shiftmap.c:680-687 (fn MapMerge) | shift.rs:242-256 (fn map_merge) | architecture | ported |
| 4 | Store unit scale terms and the shift terms, negating them when the ShiftMap is applied inverted | shiftmap.c:689-703 (fn MapMerge) | shift.rs:248-253 (fn map_merge) | architecture | ported |
| 5 | Replace the nominated ShiftMap in the list with the WinMap, recording the old invert flag, and clear that flag | shiftmap.c:704-710 (fn MapMerge) | shift.rs:243 (fn map_merge),251 (fn map_merge) | architecture | ported |
| 6 | Delegate to WinMap's MapMerge, recording the list length first | shiftmap.c:712-716 (fn MapMerge) | shift.rs:258-263 (fn map_merge) | architecture | ported |
| 7 | Detect the round trip where the merge merely turned the WinMap back into an equivalent lone ShiftMap | shiftmap.c:718-728 (fn MapMerge) | shift.rs:265-275 (fn map_merge) | architecture | ported |
| 8 | Also revert when the merge reported no change at all | shiftmap.c:729-731 (fn MapMerge) | shift.rs:277 (fn map_merge) | architecture | ported |
| 9 | Revert an inverted ShiftMap with astCopy plus negated shift terms, and report a change | shiftmap.c:733-741 (fn MapMerge) | shift.rs:288-292 (fn map_merge) | architecture | ported |
| 10 | Revert a forward ShiftMap with astClone, and report no change | shiftmap.c:742-748 (fn MapMerge) | shift.rs:288-292 (fn map_merge) | architecture | ported |
| 11 | Leave the reverted ShiftMap to be used in a forward sense | shiftmap.c:749-751 (fn MapMerge) | shift.rs:290-291 (fn map_merge) | architecture | ported |
| 12 | Return the result | shiftmap.c:755-756 (fn MapMerge) | shift.rs:295 (fn map_merge) | ceremony | ported |

## The lone ShiftMap has no reduction of its own

C gives ShiftMap no `Simplify` vtab slot, so a ShiftMap nominated on its own
reaches the same body as one in a run: it becomes a WinMap and `winmap.c`'s
`MapMerge` decides. Both reductions a lone ShiftMap can undergo come from there.
An effectively inverted one is rebuilt forward with negated shift terms by the
revert path (rows 9 and 11, `shift.rs:277-293 (fn map_merge)`). An all-zero one never comes
back at all: `win_map_merge`'s replace-with-simpler step sees every shift zero
and yields a diagonal `MatrixMap`, which reduces on to a `UnitMap`
(`winmap_merge.rs:415-430 (fn win_map_merge)`, C `winmap.c:1817 (fn MapMerge)`).

## Notes on rows 9 and 10

C reverts with `astClone` or `astCopy`, and both carry the object's `flags`.
The Rust revert clones `self`, which carries the same record, so a ShiftMap that
reached the list already recorded as simplified stays recorded across the WinMap
round trip.
Building a fresh `ShiftMap` here would drop the record and suppress the `IsSimp`
card C writes for it.

# `MapMerge` audit — ShiftMap

C source: reference/starlink-ast/src/shiftmap.c
Rust: crates/starlink-ast/src/mappings/shift.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 68ece4ad
Extension points: classified

Uncited C steps:
- shiftmap.c:660 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's whole body is a conversion to WinMap and back, so every merge rule a
ShiftMap participates in lives in `winmap.c`'s `MapMerge` and is audited in
`winmap.md`.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned index to -1 | shiftmap.c:672-673 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | shiftmap.c:675-676 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | A ShiftMap is equivalent to a WinMap with unit scaling; create a WinMap with undefined corners | shiftmap.c:678-685 (fn MapMerge) | shift.rs:250-264 (fn map_merge) | architecture | ported |
| 4 | Store unit scale terms and the shift terms, negating them when the ShiftMap is applied inverted | shiftmap.c:687-701 (fn MapMerge) | shift.rs:256-261 (fn map_merge) | architecture | ported |
| 5 | Replace the nominated ShiftMap in the list with the WinMap, recording the old invert flag, and clear that flag | shiftmap.c:702-708 (fn MapMerge) | shift.rs:251 (fn map_merge),259 (fn map_merge) | architecture | ported |
| 6 | Delegate to WinMap's MapMerge, recording the list length first | shiftmap.c:710-714 (fn MapMerge) | shift.rs:266-271 (fn map_merge) | architecture | ported |
| 7 | Detect the round trip where the merge merely turned the WinMap back into an equivalent lone ShiftMap | shiftmap.c:716-726 (fn MapMerge) | shift.rs:273-283 (fn map_merge) | architecture | ported |
| 8 | Also revert when the merge reported no change at all | shiftmap.c:727-729 (fn MapMerge) | shift.rs:285 (fn map_merge) | architecture | ported |
| 9 | Revert an inverted ShiftMap with astCopy plus negated shift terms, and report a change | shiftmap.c:731-739 (fn MapMerge) | shift.rs:296-300 (fn map_merge) | architecture | ported |
| 10 | Revert a forward ShiftMap with astClone, and report no change | shiftmap.c:740-746 (fn MapMerge) | shift.rs:296-300 (fn map_merge) | architecture | ported |
| 11 | Leave the reverted ShiftMap to be used in a forward sense | shiftmap.c:747-749 (fn MapMerge) | shift.rs:298-299 (fn map_merge) | architecture | ported |
| 12 | Return the result | shiftmap.c:753-754 (fn MapMerge) | shift.rs:303 (fn map_merge) | ceremony | ported |

## The lone ShiftMap has no reduction of its own

C gives ShiftMap no `Simplify` vtab slot, so a ShiftMap nominated on its own
reaches the same body as one in a run: it becomes a WinMap and `winmap.c`'s
`MapMerge` decides. Both reductions a lone ShiftMap can undergo come from there.
An effectively inverted one is rebuilt forward with negated shift terms by the
revert path (rows 9 and 11, `shift.rs:285-301 (fn map_merge)`). An all-zero one never comes
back at all: `win_map_merge`'s replace-with-simpler step sees every shift zero
and yields a diagonal `MatrixMap`, which reduces on to a `UnitMap`
(`winmap_merge.rs:415-430 (fn win_map_merge)`, C `winmap.c:1815 (fn MapMerge)`).

## Notes on rows 9 and 10

C reverts with `astClone` or `astCopy`, and both carry the object's `flags`.
The Rust revert clones `self`, which carries the same record, so a ShiftMap that
reached the list already recorded as simplified stays recorded across the WinMap
round trip.
Building a fresh `ShiftMap` here would drop the record and suppress the `IsSimp`
card C writes for it.

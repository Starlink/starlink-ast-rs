# `MapMerge` audit — DssMap

C source: reference/starlink-ast/src/dssmap.c
Rust: crates/starlink-ast/src/mappings/dssmap.rs
Audited: 2026-08-21 against pin 3cf4bc5c
Citations: verified against pin 77e916f2
Extension points: classified

Uncited C steps:
- dssmap.c:998 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

At the `fe26cc9b` pin C rewrote the code row 9 cites (`cba0743a`: the CNPIX test now also requires both values to be small enough to convert to an integer); stage 5 of `docs/superpowers/specs/2026-11-22-upstream-sync-fe26cc9b-design.md` ported it (`0b05f183`).

C's body runs `dssmap.c:1017-1167 (fn MapMerge)` and does exactly one thing: absorb a WinMap
that maps pixel coordinates immediately before an un-inverted DssMap, by folding
the WinMap's scale and shift into the DssMap's pixel origin and pixel size, and
rebuilding the DssMap from the amended FITS cards.

`DssMap::map_merge` (`dssmap.rs:555-567 (fn map_merge)`) calls `default_map_merge`
(`mappings/simplify.rs:1759-1851 (fn default_map_merge)`), whose neighbor attempt reaches
`DssMap::try_merge` (`dssmap.rs:605-688 (fn try_merge)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | dssmap.c:1017-1018 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | dssmap.c:1020-1021 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | The only simplification available: a WinMap adjacent to a DssMap, in series | dssmap.c:1023-1037 (fn MapMerge) | dssmap.rs:612-626 (fn try_merge) | architecture | ported |
| 4 | Temporarily set the WinMap's Invert attribute to the supplied value | dssmap.c:1038-1042 (fn MapMerge) | dssmap.rs:654 (fn try_merge) | ceremony | ported |
| 5 | Take a copy of the WinMap's scale and shift terms | dssmap.c:1043-1045 (fn MapMerge) | winmap.rs:243-275 (fn terms) | architecture | ported |
| 6 | Check the scale and shift terms are usable | dssmap.c:1046-1050 (fn MapMerge) | dssmap.rs:632-640 (fn try_merge) | architecture | ported |
| 7 | Read the keywords defining the DssMap's pixel origin and scales | dssmap.c:1051-1060 (fn MapMerge) | dssmap.rs:642-645 (fn try_merge) | architecture | ported |
| 8 | Compute new values that account for the WinMap | dssmap.c:1061-1074 (fn MapMerge) | dssmap.rs:649-661 (fn try_merge) | architecture | ported |
| 9 | CNPIX1 and CNPIX2 are integer keywords, so accept only values small enough to convert to an integer and integral to one hundredth of a pixel | dssmap.c:1075-1082 (fn MapMerge) | dssmap.rs:668-672 (fn try_merge) | architecture | ported |
| 10 | Take a copy of the FitsChan holding the DssMap's defining cards | dssmap.c:1083-1088 (fn MapMerge) | -- | ceremony | n/a: the port stores the plate parameters as fields, so it amends those directly instead of round-tripping a FitsChan; the round trip's one numeric effect, the plate center passing through its sexagesimal cards, is reproduced by `plate_centre_through_fits` (`tests/test_dss_merge_oracle.rs`) |
| 11 | Update each changed keyword in that copy | dssmap.c:1089-1119 (fn MapMerge) | dssmap.rs:676-682 (fn try_merge) | architecture | ported |
| 12 | If every keyword updated, build the new DssMap from the amended cards | dssmap.c:1120-1124 (fn MapMerge) | dssmap.rs:676-684 (fn try_merge) | architecture | ported |
| 13 | Replace the DssMap in the list with the new one, leaving the invert flag alone | dssmap.c:1125-1129 (fn MapMerge) | mappings/simplify.rs:1843-1848 (fn default_map_merge) | architecture | ported |
| 14 | Annul the WinMap and shuffle the remaining Mappings down, clearing the vacated slot | dssmap.c:1130-1141 (fn MapMerge) | mappings/simplify.rs:1848 (fn default_map_merge) | architecture | ported |
| 15 | Decrement the Mapping count and return the index of the first modified element | dssmap.c:1142-1148 (fn MapMerge) | mappings/simplify.rs:1849-1850 (fn default_map_merge) | architecture | ported |
| 16 | Annul the amended FitsChan | dssmap.c:1149-1153 (fn MapMerge) | -- | ceremony | n/a: no FitsChan is created |
| 17 | Free the scale and shift arrays | dssmap.c:1154-1157 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 18 | Re-instate the WinMap's original Invert attribute | dssmap.c:1158-1165 (fn MapMerge) | -- | ceremony | n/a: the WinMap entry is read without being mutated |
| 19 | Return the result | dssmap.c:1166-1167 (fn MapMerge) | dssmap.rs:566 (fn map_merge) | ceremony | ported |

## Row 9 — the tolerance is C's

One hundredth of a pixel is C's own figure, stated in the comment at
`dssmap.c:1075-1078 (fn MapMerge)` and applied at `dssmap.c:1079-1081 (fn MapMerge)`.
`dssmap.rs:668-672 (fn try_merge)` uses the same 0.01, so this is not a port heuristic.

## Rows 3 and 8 — which side the WinMap is on

C requires the WinMap to precede the DssMap and the DssMap to be un-inverted,
because the fold is defined on the pixel side of the plate solution. The port
reaches the same two arrangements from one branch: an un-inverted DssMap folds a
WinMap applied to its inputs, and an inverted one folds a WinMap applied to its
outputs, which is the same geometry read from the other end. That is the `self_inv`
test at `dssmap.rs:649-661 (fn try_merge)`, and the two arms are the forward and
reciprocal forms of one relation.

## Rows 5 and 4 — the direction is an argument, not a flag

C sets the WinMap's Invert attribute, reads its terms, and puts the flag back.
`WinMap::terms` (`winmap.rs:243-275 (fn terms)`), as `try_merge` calls it, takes the
applied direction as a value and returns the terms already resolved for it, so
nothing is mutated and nothing is restored.

## There is no self-reduction step, in C or here

C's DssMap `MapMerge` is the neighbor absorption and nothing else: it has no
replace-with-simpler step, and DssMap does not override the `Simplify` vtab slot,
so a nominated DssMap reduces only against a neighbor.
`DssMap::map_merge` matches that, going straight to the pairwise merge. Row 19's
Rust site is that call.

A DssMap reduction added later belongs at the top of `map_merge`, which is where
C would put one, and where the base `Simplify` driver
(`mappings/simplify.rs:1533-1587 (fn base_simplify)`) reaches it.

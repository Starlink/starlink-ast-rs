# `Simplify` / `GetDefUnc` audit — Stc

C source: reference/starlink-ast/src/stc.c
Rust: crates/starlink-ast/src/regions/stc.rs
Audited: 2026-10-09 against pin f24ee843
Citations: verified against pin 77e916f2
Extension points: classified

Uncited C steps:
- stc.c:2642 (fn Simplify) — `Local Variables:` is the local-variable declaration block, not a step
- stc.c:939 (fn GetDefUnc) — `Local Variables:` is the local-variable declaration block, not a step

stc.c has no `MapMerge`; an Stc reaches a neighbor only through the Region it
encapsulates. `Simplify` (`stc.c:2655-2804 (fn Simplify)`) simplifies the Region
part, moves any negation onto the encapsulated Region, re-defines that Region in
the current Frame, and does the same for each Region in the AstroCoords
elements. `GetDefUnc` (`stc.c:943-968 (fn GetDefUnc)`) prefers the encapsulated
Region's own uncertainty.

`Stc::simplified` (`regions/stc.rs:1308-1378 (fn simplified)`) and `Stc::get_def_unc`
(`regions/stc.rs:1111-1117 (fn get_def_unc)`) are the two.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | `Simplify`: check the global error status | stc.c:2655-2656 (fn Simplify) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 2 | Invoke the parent Region `Simplify`, which simplifies the FrameSet and the uncertainty | stc.c:2658-2660 (fn Simplify) | regions/stc.rs:1309-1318 (fn simplified) | architecture | ported |
| 3 | If the Stc is negated, move the negation onto the encapsulated Region | stc.c:2662-2664 (fn Simplify) | regions/stc.rs:1327 (fn simplified) | architecture | ported |
| 4 | Copy the supplied Stc first if the parent returned it unchanged | stc.c:2666-2672 (fn Simplify) | regions/stc.rs:1320-1325 (fn simplified),1328 (fn simplified) | architecture | ported |
| 5 | Negate both the Stc and its encapsulated Region | stc.c:2674-2679 (fn Simplify) | regions/stc.rs:1329-1330 (fn simplified) | architecture | ported |
| 6 | Get the base->current Mapping and the current Frame | stc.c:2681-2684 (fn Simplify) | regions/stc.rs:1333-1338 (fn simplified) | architecture | ported |
| 7 | Where that Mapping is not a UnitMap, map the encapsulated Region into the current Frame and simplify it | stc.c:2686-2694 (fn Simplify) | regions/stc.rs:1345-1347 (fn simplified),1351 (fn simplified) | architecture | ported |
| 8 | Otherwise simplify the encapsulated Region as it is | stc.c:2696-2701 (fn Simplify) | regions/stc.rs:1343-1344 (fn simplified) | architecture | ported |
| 9 | If the encapsulated Region changed, store it in the returned Stc | stc.c:2703-2705 (fn Simplify) | regions/stc.rs:1352 (fn simplified) | architecture | ported |
| 10 | Copy the supplied Stc first if that has not been done | stc.c:2707-2713 (fn Simplify) | regions/stc.rs:1353 (fn simplified) | architecture | ported |
| 11 | Store the new Region, annulling the old | stc.c:2715-2719 (fn Simplify) | regions/stc.rs:1354 (fn simplified) | architecture | ported |
| 12 | The Region now describes the current Frame, so give the Stc a FrameSet of that Frame alone | stc.c:2721-2727 (fn Simplify) | regions/stc.rs:1355-1357 (fn simplified) | architecture | ported |
| 13 | Free the simplified Region pointer | stc.c:2729-2730 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 14 | Loop round the AstroCoords elements | stc.c:2732-2735 (fn Simplify) | regions/stc.rs:1360 (fn simplified) | architecture | ported |
| 15 | Get a pointer to the element's KeyMap | stc.c:2737-2739 (fn Simplify) | -- | ceremony | n/a: the loop indexes the Stc's KeyMaps where they are stored |
| 16 | Loop round the keys that may hold a Region | stc.c:2741-2743 (fn Simplify) | regions/stc.rs:1361 (fn simplified) | architecture | ported |
| 17 | Get the Region the KeyMap holds for the key, if any | stc.c:2745-2747 (fn Simplify) | regions/stc.rs:1362-1364 (fn simplified) | architecture | ported |
| 18 | Map the Region into the new base Frame unless the Mapping is a UnitMap | stc.c:2749-2764 (fn Simplify) | regions/stc.rs:1365 (fn simplified),1345-1347 (fn simplified) | architecture | ported |
| 19 | Simplify the Region | stc.c:2766-2767 (fn Simplify) | regions/stc.rs:1365 (fn simplified),1344 (fn simplified) | architecture | ported |
| 20 | If it changed, copy the supplied Stc first if needed, and store it back with its comment | stc.c:2769-2784 (fn Simplify) | regions/stc.rs:1366-1369 (fn simplified) | architecture | ported |
| 21 | Free the Region pointers, and close the loops | stc.c:2786-2794 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 22 | Free the Mapping and Frame | stc.c:2796-2798 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 23 | Annul the result if an error occurred | stc.c:2800-2801 (fn Simplify) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 24 | Return the result | stc.c:2803-2804 (fn Simplify) | regions/stc.rs:1373-1377 (fn simplified) | architecture | ported |
| 25 | `GetDefUnc`: initialize | stc.c:943-944 (fn GetDefUnc) | -- | ceremony | n/a: the Rust returns `AstResult<DynRegion>`, so there is no sentinel to initialize |
| 26 | Check the global error status | stc.c:946-947 (fn GetDefUnc) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 27 | Get a pointer to the Stc | stc.c:949-950 (fn GetDefUnc) | -- | ceremony | n/a: the Rust method already has `&self` |
| 28 | Use the encapsulated Region's own uncertainty, in its current Frame, which is the Stc's base Frame | stc.c:952-957 (fn GetDefUnc) | regions/stc.rs:1112-1113 (fn get_def_unc) | architecture | ported |
| 29 | Otherwise use the Region default | stc.c:959-962 (fn GetDefUnc) | regions/stc.rs:1114-1116 (fn get_def_unc) | architecture | ported |
| 30 | Annul the result if an error occurred | stc.c:964-965 (fn GetDefUnc) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 31 | Return the default uncertainty Region | stc.c:967-968 (fn GetDefUnc) | regions/stc.rs:1112-1116 (fn get_def_unc) | architecture | ported |

## Rows 3 to 5 — moving the negation

An Stc's Negated is read from and set on its encapsulated Region, so after
`astNegate( stc )` and `astNegate( stc->region )` the Region is negated once
more and the Stc's own field is cleared to false: the Stc stays negated, through
its Region. The port's `negate` sets both, as stc.c `SetNegated` does
(`regions/stc.rs:1329-1330 (fn simplified)`), and the net state is the same.

## Rows 4, 10 and 20 — the copy

C copies the supplied Stc the first time it is about to change it, unless the
parent `Simplify` already returned a new one. `astCopy` clears `RegionFS` on the
copy and on each Region it holds, so the port clears it there too, once
(`regions/stc.rs:1320-1325 (fn simplified)`), and returns the copy, with `true` for
"simplified", exactly when C returns a pointer other than the one supplied.

## Rows 7, 8, 18 and 19 — "changed"

C tests whether `astSimplify` gave back a different pointer. Where the Mapping is
not a UnitMap the Region simplified is a new, mapped one, so the test always
passes; where it is a UnitMap the port asks `simplify_reporting_change`
(`regions/stc.rs:1343-1348 (fn simplified)`).

# `MapMerge` audit — SpecMap

C source: reference/starlink-ast/src/specmap.c
Rust: crates/starlink-ast/src/mappings/specmap.rs
Audited: 2026-09-02 against pin 3e60abaa
Citations: verified against pin 591b351c
Extension points: classified

Uncited C steps:
- specmap.c:2257 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's body runs `specmap.c:2291-2672 (fn MapMerge)`, the same architecture as SlaMap and
TimeMap: gather the conversion steps of a run of adjacent SpecMaps, normalize
each for its applied direction, cancel adjacent inverse pairs until nothing more
goes, and rebuild one SpecMap or a UnitMap.

`SpecMap::map_merge` (`specmap.rs:1789-1796 (fn map_merge)`) delegates to `spec_map_merge`
(`specmap.rs:1573-1642 (fn spec_map_merge)`); the helpers are `normalized_steps`
(`specmap.rs:1491-1515 (fn normalized_steps)`), `steps_cancel`
(`specmap.rs:1468-1482 (fn steps_cancel)`), `simplify_steps`
(`specmap.rs:1540-1561 (fn simplify_steps)`) and `reset_cached_args`
(`specmap.rs:1527-1534 (fn reset_cached_args)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | specmap.c:2291-2293 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | specmap.c:2294-2296 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | SpecMaps merge only in series, or when only one Mapping is present | specmap.c:2297-2301 (fn MapMerge) | specmap.rs:1578-1580 (fn spec_map_merge) | architecture | ported |
| 4 | Save the nominated SpecMap's input count | specmap.c:2302-2304 (fn MapMerge) | specmap.rs:1584 (fn spec_map_merge) | architecture | ported |
| 5 | Initialize the step count to the number in the nominated SpecMap | specmap.c:2305-2308 (fn MapMerge) | specmap.rs:1610 (fn spec_map_merge) | architecture | ported |
| 6 | Search adjacent lower-numbered Mappings for SpecMaps of the same axis count, accumulating step counts | specmap.c:2309-2320 (fn MapMerge) | specmap.rs:1590-1593 (fn spec_map_merge) | architecture | ported |
| 7 | Search adjacent higher-numbered Mappings the same way | specmap.c:2321-2330 (fn MapMerge) | specmap.rs:1594-1597 (fn spec_map_merge) | architecture | ported |
| 8 | Remember the initial number of transformation steps | specmap.c:2331-2333 (fn MapMerge) | specmap.rs:1602 (fn spec_map_merge),1609 (fn spec_map_merge) | architecture | ported |
| 9 | Allocate memory for the accumulated step list | specmap.c:2334-2340 (fn MapMerge) | -- | ceremony | n/a: a `Vec` grows as the steps are appended |
| 10 | Loop to obtain the transformation data for each SpecMap being merged | specmap.c:2341-2344 (fn MapMerge) | specmap.rs:1604-1612 (fn spec_map_merge) | architecture | ported |
| 11 | Take each SpecMap and note whether it is being applied in its inverse direction | specmap.c:2345-2349 (fn MapMerge) | specmap.rs:1605-1608 (fn spec_map_merge) | architecture | ported |
| 12 | Set loop limits and an increment so the steps are scanned forward or in reverse as that direction dictates | specmap.c:2350-2356 (fn MapMerge) | specmap.rs:1495-1497 (fn normalized_steps) | architecture | ported |
| 13 | Loop through each transformation step in the SpecMap | specmap.c:2357-2359 (fn MapMerge) | specmap.rs:1495-1498 (fn normalized_steps) | architecture | ported |
| 14 | Store the step's type code, obtain its argument count from `CvtString`, and copy the arguments | specmap.c:2360-2369 (fn MapMerge) | specmap.rs:1500 (fn normalized_steps),1508 (fn normalized_steps) | architecture | ported |
| 15 | An inverted SpecMap must not only accumulate its steps in reverse but apply each in reverse; define macros for the changes that needs | specmap.c:2370-2376 (fn MapMerge) | specmap.rs:1492-1494 (fn normalized_steps),1496 (fn normalized_steps) | architecture | ported |
| 16 | Macro exchanging a transformation type code for its inverse | specmap.c:2377-2385 (fn MapMerge) | specmap.rs:1499 (fn normalized_steps) | architecture | ported |
| 17 | Macro exchanging the code and reciprocating a specified argument | specmap.c:2386-2406 (fn MapMerge) | specmap.rs:1502-1508 (fn normalized_steps) | architecture | ported |
| 18 | Macro exchanging the code and negating a specified argument | specmap.c:2407-2423 (fn MapMerge) | -- | ceremony | n/a: `SWAP_CODES3` is defined at 2374 and undefined at 2419 without ever being invoked, so no conversion in the class uses it |
| 19 | Apply the macros only where the SpecMap is inverted | specmap.c:2424-2426 (fn MapMerge) | specmap.rs:1492-1494 (fn normalized_steps) | architecture | ported |
| 20 | Exchange the nine code pairs whose inversion leaves the arguments alone | specmap.c:2427-2437 (fn MapMerge) | specmap.rs:410-421 (fn inverse) | architecture | ported |
| 21 | Exchange the eight code pairs whose inversion also reciprocates the frequency correction factor | specmap.c:2438-2450 (fn MapMerge) | specmap.rs:1502-1508 (fn normalized_steps) | architecture | ported |
| 22 | Undefine the local macros | specmap.c:2451-2455 (fn MapMerge) | -- | ceremony | n/a: the Rust code has no macros to scope |
| 23 | Count the accumulated transformation steps | specmap.c:2456-2460 (fn MapMerge) | specmap.rs:1611 (fn spec_map_merge) | architecture | ported |
| 24 | Loop, simplifying the step sequence until no further improvement is possible | specmap.c:2461-2465 (fn MapMerge) | specmap.rs:1542-1559 (fn simplify_steps) | architecture | ported |
| 25 | Examine each remaining transformation step in turn | specmap.c:2466-2469 (fn MapMerge) | specmap.rs:1545 (fn simplify_steps) | architecture | ported |
| 26 | Initially assume the current step will be retained | specmap.c:2470-2472 (fn MapMerge) | -- | ceremony | n/a: the Rust pass removes the eliminated steps instead of marking the survivors |
| 27 | Every simplification in this class combines adjacent steps, so apply them only while two steps remain | specmap.c:2473-2477 (fn MapMerge) | specmap.rs:1545 (fn simplify_steps) | architecture | ported |
| 28 | Macro testing whether two adjacent type codes have given values | specmap.c:2478-2483 (fn MapMerge) | specmap.rs:1469 (fn steps_cancel) | architecture | ported |
| 29 | Macro testing the same pair either way round | specmap.c:2484-2489 (fn MapMerge) | specmap.rs:1469 (fn steps_cancel) | architecture | ported |
| 30 | Eliminate a correction followed by its inverse, starting with the conversions that have no user-supplied arguments | specmap.c:2490-2504 (fn MapMerge) | specmap.rs:1473-1474 (fn steps_cancel) | architecture | ported |
| 31 | The same for conversions with a single user-supplied argument | specmap.c:2505-2511 (fn MapMerge) | specmap.rs:1473-1480 (fn steps_cancel) | architecture | ported |
| 32 | The same with two user-supplied arguments | specmap.c:2512-2523 (fn MapMerge) | specmap.rs:1473-1480 (fn steps_cancel) | architecture | ported |
| 33 | The same with three user-supplied arguments | specmap.c:2524-2536 (fn MapMerge) | specmap.rs:1473-1480 (fn steps_cancel) | architecture | ported |
| 34 | The same with six user-supplied arguments | specmap.c:2537-2556 (fn MapMerge) | specmap.rs:1473-1480 (fn steps_cancel) | architecture | ported |
| 35 | Undefine the local macros | specmap.c:2557-2561 (fn MapMerge) | -- | ceremony | n/a: the Rust code has no macros to scope |
| 36 | A step being kept advances the index identifying its new location | specmap.c:2562-2567 (fn MapMerge) | specmap.rs:1553 (fn simplify_steps) | architecture | ported |
| 37 | Copy the step's data down when its new location differs from its current one | specmap.c:2568-2580 (fn MapMerge) | specmap.rs:1547-1548 (fn simplify_steps) | architecture | ported |
| 38 | Quit when a pass reduced no steps | specmap.c:2581-2585 (fn MapMerge) | specmap.rs:1556-1558 (fn simplify_steps) | architecture | ported |
| 39 | Note how many transformation steps now remain | specmap.c:2586-2589 (fn MapMerge) | -- | ceremony | n/a: the surviving steps are the `Vec`'s contents, so its length is the count |
| 40 | Determine how many Mappings condensing the run eliminates | specmap.c:2590-2594 (fn MapMerge) | specmap.rs:1614 (fn spec_map_merge) | architecture | ported |
| 41 | Determine whether the replacement can be a UnitMap, which needs every step eliminated | specmap.c:2595-2599 (fn MapMerge) | specmap.rs:1616 (fn spec_map_merge) | architecture | ported |
| 42 | Determine whether simplification is possible, on any of the four clauses | specmap.c:2600-2608 (fn MapMerge) | specmap.rs:1618 (fn spec_map_merge) | architecture | ported |
| 43 | Do nothing more unless simplification is possible | specmap.c:2609-2611 (fn MapMerge) | specmap.rs:1619-1621 (fn spec_map_merge) | architecture | ported |
| 44 | Create the UnitMap replacement where that is the answer, its axis count that of an existing Mapping, so within `AST__MXAXES` (`UnitMap::within_limit`) | specmap.c:2612-2616 (fn MapMerge) | specmap.rs:1623-1624 (fn spec_map_merge) | architecture | ported |
| 45 | Otherwise create a replacement SpecMap and add each surviving step to it | specmap.c:2617-2626 (fn MapMerge) | specmap.rs:1628-1639 (fn spec_map_merge) | architecture | ported |
| 46 | Annul the pointers to the Mappings being eliminated | specmap.c:2627-2632 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 47 | Insert the replacement pointer with a cleared invert value | specmap.c:2633-2636 (fn MapMerge) | specmap.rs:1640 (fn spec_map_merge) | architecture | ported |
| 48 | Move the subsequent Mapping information down to close the gap | specmap.c:2637-2642 (fn MapMerge) | specmap.rs:1640 (fn spec_map_merge) | architecture | ported |
| 49 | Blank out the information left at the end of the arrays | specmap.c:2643-2648 (fn MapMerge) | -- | ceremony | n/a: the list is a `Vec`, so the removed entries leave no slots to blank |
| 50 | Decrement the Mapping count and return the index of the first eliminated Mapping | specmap.c:2649-2653 (fn MapMerge) | specmap.rs:1640-1641 (fn spec_map_merge) | architecture | ported |
| 51 | Annul the new Mapping if an error occurred | specmap.c:2654-2660 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, and owned values are dropped |
| 52 | Free the memory used for the transformation steps | specmap.c:2661-2667 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 53 | Clear the returned value if an error occurred | specmap.c:2668-2670 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 54 | Return the result | specmap.c:2671-2672 (fn MapMerge) | specmap.rs:1641 (fn spec_map_merge) | ceremony | ported |

## Rows 4, 6 and 7 — C's axis-count guard

C stops the run at a SpecMap whose `astGetNin` differs from the nominee's: a
SpecMap has 1 or 3 axes (`specmap.c:4754-4759 (fn astInitSpecMap_)`). The port
saves the nominee's count and `is_spec` tests it beside the class
(`specmap.rs:1584-1586 (fn spec_map_merge)`), and the SpecMap or UnitMap that
replaces the run has that many axes.

In a *series* list the guard does not change the result, since a SpecMap's input
and output counts are equal, so adjacent SpecMaps already agree. It is kept
because C has it.

## Rows 30 to 34 — the argument count is read from the type

C writes a separate test per argument count because its macro needs the count
spelled out. `steps_cancel` asks the conversion type for its `nargs()`
(`specmap.rs:1473 (fn steps_cancel)`) and compares that many, which covers none, one, two,
three and six without enumerating them. The cached arguments beyond `nargs()` are
excluded from the comparison, which is C's "we do not need to test values stored
internally".

`reset_cached_args` then clears those slots on the rebuilt SpecMap
(`specmap.rs:1529-1532 (fn reset_cached_args)`), which is what C's `AddSpecCvt` does when a
step is added to a new SpecMap (`specmap.c:743 (fn AddSpecCvt)`), so a cached correction
factor from before the merge cannot leak into the replacement.

## Rows 25, 36 and 37 — compaction in place, or removal

C rewrites the step array in place: a surviving step is copied down over the
eliminated ones and `ikeep` tracks where the next survivor lands, so the pass
ends with the survivors packed at the front and `nstep` reset to `ikeep + 1`.
`simplify_steps` removes the eliminated steps from the `Vec` instead, which packs
the survivors by construction. The two agree on the surviving sequence because
both keep the steps in their original relative order and both consume the second
step of a cancelling pair — C by incrementing `istep`, the port by removing both
entries at once.

## Row 18 — a macro C defines and never uses

`SWAP_CODES3` negates an argument rather than reciprocating it. No `SpecMap`
conversion needs that on inversion, so C invokes the macro nowhere between its
definition and its `#undef`. There is nothing to port, and the port's inversion
table (`specmap.rs:410-421 (fn inverse)`) correspondingly has no negating case.

## Row 3 — the `*nmap == 1` disjunct is unreachable

C's guard admits a parallel nomination when the list holds a single Mapping. The
only caller that passes `series == 0` is a parallel CmpMap's own `MapMerge`, whose
list always holds both components, and the base `Simplify` nominates with
`series = 1` (`mapping.c:17003-17015 (fn Simplify)`). So the disjunct cannot be reached, and
`spec_map_merge` delegating every parallel nomination to `default_map_merge` is
equivalent rather than narrower.

## A lone SpecMap reaches the same body

C gives SpecMap no `Simplify` vtab slot, so a SpecMap nominated on its own arrives
here as a run of one: `ngone` is zero and the `simpler` test reduces to "the step
list shortened, emptied, or the SpecMap is applied inverted". Cancelling adjacent
inverse steps and rebuilding forward — with the cached argument slots blanked by
the rebuild, as C's `AddSpecCvt` does — is every reduction a lone SpecMap has. The
`where_inv` term is the list's flag, not the object's, since `flatten` resets every
leaf to forward.

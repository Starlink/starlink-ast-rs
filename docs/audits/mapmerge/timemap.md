# `MapMerge` audit — TimeMap

C source: reference/starlink-ast/src/timemap.c
Rust: crates/starlink-ast/src/mappings/timemap.rs
Audited: 2026-09-02 against pin 3e60abaa
Citations: verified against pin b8c42f7b
Extension points: classified

Uncited C steps:
- timemap.c:2091 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's body runs `timemap.c:2122-2482 (fn MapMerge)`, the same architecture as SlaMap and
SpecMap: gather the conversion steps of a run of adjacent TimeMaps, normalize
each for its applied direction, drop no-effect steps and cancel adjacent inverse
pairs until nothing more goes, then rebuild one TimeMap or a UnitMap.

`TimeMap::map_merge` (`timemap.rs:1392-1399 (fn map_merge)`) delegates to `time_map_merge`
(`timemap.rs:1252-1302 (fn time_map_merge)`); the helpers are `time_normalized_steps`
(`timemap.rs:1102-1141 (fn time_normalized_steps)`), `time_steps_cancel`
(`timemap.rs:1144-1181 (fn time_steps_cancel)`), `time_step_is_no_effect`
(`timemap.rs:1186-1198 (fn time_step_is_no_effect)`) and `time_simplify_steps`
(`timemap.rs:1205-1242 (fn time_simplify_steps)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | timemap.c:2122-2124 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | timemap.c:2125-2127 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | TimeMaps merge only in series, or when only one Mapping is present | timemap.c:2128-2132 (fn MapMerge) | timemap.rs:1257-1259 (fn time_map_merge) | architecture | ported |
| 4 | Initialize the step count to the number in the nominated TimeMap | timemap.c:2133-2136 (fn MapMerge) | timemap.rs:1274 (fn time_map_merge),1280 (fn time_map_merge) | architecture | ported |
| 5 | Search adjacent lower-numbered Mappings for TimeMaps, accumulating their step counts | timemap.c:2137-2147 (fn MapMerge) | timemap.rs:1264-1267 (fn time_map_merge) | architecture | ported |
| 6 | Search adjacent higher-numbered Mappings the same way | timemap.c:2148-2156 (fn MapMerge) | timemap.rs:1268-1271 (fn time_map_merge) | architecture | ported |
| 7 | Remember the initial number of transformation steps | timemap.c:2157-2159 (fn MapMerge) | timemap.rs:1274 (fn time_map_merge),1280 (fn time_map_merge) | architecture | ported |
| 8 | Allocate memory for the accumulated step list | timemap.c:2160-2166 (fn MapMerge) | -- | ceremony | n/a: a `Vec` grows as the steps are appended |
| 9 | Loop to obtain the transformation data for each TimeMap being merged | timemap.c:2167-2170 (fn MapMerge) | timemap.rs:1276-1283 (fn time_map_merge) | architecture | ported |
| 10 | Take each TimeMap and note whether it is being applied in its inverse direction | timemap.c:2171-2175 (fn MapMerge) | timemap.rs:1277-1279 (fn time_map_merge) | architecture | ported |
| 11 | Set loop limits and an increment so the steps are scanned forward or in reverse as that direction dictates | timemap.c:2176-2182 (fn MapMerge) | timemap.rs:1106-1108 (fn time_normalized_steps) | architecture | ported |
| 12 | Loop through each transformation step in the TimeMap | timemap.c:2183-2185 (fn MapMerge) | timemap.rs:1106-1109 (fn time_normalized_steps) | architecture | ported |
| 13 | Store the step's type code, obtain its argument count from `CvtString`, and copy the arguments | timemap.c:2186-2196 (fn MapMerge) | timemap.rs:1121-1131 (fn time_normalized_steps) | architecture | ported |
| 14 | An inverted TimeMap must not only accumulate its steps in reverse but apply each in reverse; define macros for the changes that needs | timemap.c:2197-2203 (fn MapMerge) | timemap.rs:1103-1105 (fn time_normalized_steps),1108-1109 (fn time_normalized_steps) | architecture | ported |
| 15 | Macro exchanging a transformation type code for its inverse | timemap.c:2204-2214 (fn MapMerge) | timemap.rs:1110 (fn time_normalized_steps),1133 (fn time_normalized_steps) | architecture | ported |
| 16 | Macro exchanging the code and swapping the order of its two arguments | timemap.c:2215-2231 (fn MapMerge) | timemap.rs:1111-1127 (fn time_normalized_steps) | architecture | ported |
| 17 | Apply the macros only where the TimeMap is inverted | timemap.c:2232-2234 (fn MapMerge) | timemap.rs:1103-1105 (fn time_normalized_steps) | architecture | ported |
| 18 | Exchange the ten code pairs whose inversion leaves the arguments alone | timemap.c:2235-2246 (fn MapMerge) | timemap.rs:1110 (fn time_normalized_steps) | architecture | ported |
| 19 | Exchange the four code pairs whose inversion also swaps the offset values | timemap.c:2247-2255 (fn MapMerge) | timemap.rs:1111-1127 (fn time_normalized_steps) | architecture | ported |
| 20 | Undefine the local macros | timemap.c:2256-2259 (fn MapMerge) | -- | ceremony | n/a: the Rust code has no macros to scope |
| 21 | Count the accumulated transformation steps | timemap.c:2260-2264 (fn MapMerge) | timemap.rs:1281-1282 (fn time_map_merge) | architecture | ported |
| 22 | Loop, simplifying the step sequence until no further improvement is possible | timemap.c:2265-2269 (fn MapMerge) | timemap.rs:1207-1240 (fn time_simplify_steps) | architecture | ported |
| 23 | Examine each remaining transformation step in turn | timemap.c:2270-2273 (fn MapMerge) | timemap.rs:1211-1227 (fn time_simplify_steps) | architecture | ported |
| 24 | Initially assume the current step will be retained | timemap.c:2274-2276 (fn MapMerge) | -- | ceremony | n/a: the Rust passes remove the eliminated steps instead of marking the survivors |
| 25 | Eliminate a change of system that has no effect: MJDTOMJD, MJDTOJD or JDTOMJD with a zero net offset | timemap.c:2277-2283 (fn MapMerge) | timemap.rs:1186-1198 (fn time_step_is_no_effect) | architecture | ported |
| 26 | Every other simplification combines adjacent steps, so apply them only while two steps remain | timemap.c:2284-2288 (fn MapMerge) | timemap.rs:1212 (fn time_simplify_steps) | architecture | ported |
| 27 | Macro testing whether two adjacent type codes have given values | timemap.c:2289-2294 (fn MapMerge) | timemap.rs:1149 (fn time_steps_cancel) | architecture | ported |
| 28 | Macro testing the same pair either way round | timemap.c:2295-2300 (fn MapMerge) | timemap.rs:1149 (fn time_steps_cancel),1155-1164 (fn time_steps_cancel) | architecture | ported |
| 29 | Eliminate a correction followed by its inverse where the one user-supplied argument is unchanged | timemap.c:2301-2315 (fn MapMerge) | timemap.rs:1174-1180 (fn time_steps_cancel) | architecture | ported |
| 30 | The same for conversions with two user-supplied arguments that inversion swaps | timemap.c:2316-2328 (fn MapMerge) | timemap.rs:1156-1172 (fn time_steps_cancel) | architecture | ported |
| 31 | The same for two user-supplied arguments that inversion does not swap | timemap.c:2329-2338 (fn MapMerge) | timemap.rs:1174-1180 (fn time_steps_cancel) | architecture | ported |
| 32 | The same with three user-supplied arguments | timemap.c:2339-2350 (fn MapMerge) | timemap.rs:1174-1180 (fn time_steps_cancel) | architecture | ported |
| 33 | The same with five user-supplied arguments | timemap.c:2351-2366 (fn MapMerge) | timemap.rs:1174-1180 (fn time_steps_cancel) | architecture | ported |
| 34 | Undefine the local macros | timemap.c:2367-2371 (fn MapMerge) | -- | ceremony | n/a: the Rust code has no macros to scope |
| 35 | A step being kept advances the index identifying its new location | timemap.c:2372-2377 (fn MapMerge) | timemap.rs:1222 (fn time_simplify_steps),1232 (fn time_simplify_steps) | architecture | ported |
| 36 | Copy the step's data down when its new location differs from its current one | timemap.c:2378-2390 (fn MapMerge) | timemap.rs:1214-1215 (fn time_simplify_steps),1228 (fn time_simplify_steps) | architecture | ported |
| 37 | Quit when a pass reduced no steps | timemap.c:2391-2395 (fn MapMerge) | timemap.rs:1237-1239 (fn time_simplify_steps) | architecture | ported |
| 38 | Note how many transformation steps now remain | timemap.c:2396-2399 (fn MapMerge) | -- | ceremony | n/a: the surviving steps are the `Vec`'s contents, so its length is the count |
| 39 | Determine how many Mappings condensing the run eliminates | timemap.c:2400-2404 (fn MapMerge) | timemap.rs:1285 (fn time_map_merge) | architecture | ported |
| 40 | Determine whether the replacement can be a UnitMap, which needs every step eliminated | timemap.c:2405-2409 (fn MapMerge) | timemap.rs:1287 (fn time_map_merge) | architecture | ported |
| 41 | Determine whether simplification is possible, on any of the four clauses | timemap.c:2410-2418 (fn MapMerge) | timemap.rs:1288 (fn time_map_merge) | architecture | ported |
| 42 | Do nothing more unless simplification is possible | timemap.c:2419-2421 (fn MapMerge) | timemap.rs:1289-1291 (fn time_map_merge) | architecture | ported |
| 43 | Create the UnitMap replacement where that is the answer, its axis count that of an existing Mapping, so within `AST__MXAXES` (`UnitMap::within_limit`) | timemap.c:2422-2426 (fn MapMerge) | timemap.rs:1293-1294 (fn time_map_merge) | architecture | ported |
| 44 | Otherwise create a replacement TimeMap and add each surviving step to it | timemap.c:2427-2436 (fn MapMerge) | timemap.rs:1295-1299 (fn time_map_merge) | architecture | ported |
| 45 | Annul the pointers to the Mappings being eliminated | timemap.c:2437-2442 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 46 | Insert the replacement pointer with a cleared invert value | timemap.c:2443-2446 (fn MapMerge) | timemap.rs:1300 (fn time_map_merge) | architecture | ported |
| 47 | Move the subsequent Mapping information down to close the gap | timemap.c:2447-2452 (fn MapMerge) | timemap.rs:1300 (fn time_map_merge) | architecture | ported |
| 48 | Blank out the information left at the end of the arrays | timemap.c:2453-2458 (fn MapMerge) | -- | ceremony | n/a: the list is a `Vec`, so the removed entries leave no slots to blank |
| 49 | Decrement the Mapping count and return the index of the first eliminated Mapping | timemap.c:2459-2463 (fn MapMerge) | timemap.rs:1300-1301 (fn time_map_merge) | architecture | ported |
| 50 | Annul the new Mapping if an error occurred | timemap.c:2464-2470 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, and owned values are dropped |
| 51 | Free the memory used for the transformation steps | timemap.c:2471-2477 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 52 | Clear the returned value if an error occurred | timemap.c:2478-2480 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 53 | Return the result | timemap.c:2481-2482 (fn MapMerge) | timemap.rs:1301 (fn time_map_merge) | ceremony | ported |

## Row 25 — the test is on the derived offset, not the supplied pair

C drops a step whose derived net offset is zero, and applies that to all three of
`AST__MJDTOMJD`, `AST__MJDTOJD` and `AST__JDTOMJD`, testing `cvtargs[istep][2]`.
`time_step_is_no_effect` tests the same three types against the same `args[2]`.

Testing the supplied pair instead would agree only for `MjdToMjd`, where
`args[2] = args[0] - args[1]`. For the other two, `args[2]` carries the 2400000.5
constant (`timemap.c:524 (fn AddArgs)`,511), so an `MjdToJd` whose output offset exactly
absorbs that constant is a no-op only the derived value can see.

## Rows 29 to 33 — the swap set is what distinguishes the argument counts

C separates two-argument conversions into those inversion swaps and those it does
not, and then handles three and five arguments. `time_steps_cancel`
(`timemap.rs:1144-1181 (fn time_steps_cancel)`) carries the swapping set explicitly
(`timemap.rs:1156-1165 (fn time_steps_cancel)`) and otherwise compares `nargs()` arguments in
order, which covers the remaining counts without enumerating them. The set is the
same one row 19 uses for the inversion itself, which is why the two lists agree
term for term.

## Rows 23, 35 and 36 — compaction in place, or removal

C rewrites the step array in place: a surviving step is copied down over the
eliminated ones and `ikeep` tracks where the next survivor lands, so the pass
ends with the survivors packed at the front and `nstep` reset to `ikeep + 1`.
`time_simplify_steps` removes the eliminated steps from the `Vec` instead, which
packs the survivors by construction. The two agree on the surviving sequence
because both keep the steps in their original relative order and both consume the
second step of a cancelling pair — C by advancing `istep`, the port by removing
both entries at once.

## Row 3 — the `*nmap == 1` disjunct is unreachable

C's guard admits a parallel nomination when the list holds a single Mapping. The
only caller that passes `series == 0` is a parallel CmpMap's own `MapMerge`, whose
list always holds both components, and the base `Simplify` nominates with
`series = 1` (`mapping.c:17038-17050 (fn Simplify)`). So the disjunct cannot be reached, and
`time_map_merge` delegating every parallel nomination to `default_map_merge` is
equivalent rather than narrower.

## A lone TimeMap reaches the same body

C gives TimeMap no `Simplify` vtab slot, so a TimeMap nominated on its own arrives
here as a run of one: `ngone` is zero and the `simpler` test reduces to "the step
list shortened, emptied, or the TimeMap is applied inverted". Dropping no-effect
steps, cancelling adjacent inverse pairs and rebuilding forward is every reduction
a lone TimeMap has. The `where_inv` term is the list's flag, not the object's,
since `flatten` resets every leaf to forward.

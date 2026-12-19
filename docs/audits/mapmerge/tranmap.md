# `MapMerge` audit — TranMap

C source: reference/starlink-ast/src/tranmap.c
Rust: crates/starlink-ast/src/mappings/tranmap.rs
Audited: 2026-08-24 against pin d0346c0d
Citations: verified against pin b8c42f7b
Extension points: classified

Uncited C steps:
- tranmap.c:800 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's body runs `tranmap.c:825-1025 (fn MapMerge)`. It simplifies the TranMap on its own — an
either/or between normalizing an inverted TranMap and simplifying its two
component Mappings, with a third case that collapses a TranMap whose components
are inverses of each other — and then, failing that, merges with a neighboring
TranMap by composing the two forward components and the two inverse components.

All of that is `TranMap::map_merge` (`tranmap.rs:557-611 (fn map_merge)`); the self-reduction
is `TranMap::reduced_on_own` (`tranmap.rs:358-428 (fn reduced_on_own)`) and the neighbor merge
is `TranMap::merge_with_higher` (`tranmap.rs:287-349 (fn merge_with_higher)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | tranmap.c:825-826 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the inherited status and bail out | tranmap.c:828-829 (fn MapMerge) | -- | architecture | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Get a typed pointer to this TranMap | tranmap.c:831-833 (fn MapMerge) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | Take the two component Mappings, temporarily restoring their construction Invert values | tranmap.c:834-844 (fn MapMerge) | -- | architecture | n/a: the components are stored with the Invert flags they had at construction (`tranmap.rs:132-133 (fn new)`) and the merge never mutates them, so there is nothing to set or put back |
| 5 | Simplify the TranMap on its own | tranmap.c:845-847 (fn MapMerge) | tranmap.rs:566-587 (fn map_merge) | architecture | ported |
| 6 | If the TranMap is inverted, replace it with an equal forward one by inverting and swapping the components, and stop there | tranmap.c:848-861 (fn MapMerge) | tranmap.rs:363-370 (fn reduced_on_own) | architecture | ported |
| 7 | Otherwise try to simplify each component Mapping | tranmap.c:862-866 (fn MapMerge) | tranmap.rs:382-383 (fn reduced_on_own) | architecture | ported |
| 8 | Assume something simplified if either pointer changed | tranmap.c:867-869 (fn MapMerge) | tranmap.rs:391 (fn reduced_on_own) | architecture | ported |
| 9 | Build a new TranMap from the simplified components | tranmap.c:870-874 (fn MapMerge) | tranmap.rs:391-396 (fn reduced_on_own) | architecture | ported |
| 10 | Otherwise, if both components are defined in both directions | tranmap.c:875-878 (fn MapMerge) | tranmap.rs:403-407 (fn reduced_on_own) | architecture | ported |
| 11 | Form a series CmpMap of the two components with the second inverted | tranmap.c:879-884 (fn MapMerge) | tranmap.rs:408-410 (fn reduced_on_own) | architecture | ported |
| 12 | If that CmpMap simplifies to a UnitMap the components are equal, so replace the whole TranMap with one of them | tranmap.c:885-898 (fn MapMerge) | tranmap.rs:412-424 (fn reduced_on_own) | architecture | ported |
| 13 | Release resources | tranmap.c:899-908 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 14 | Merge with a neighboring TranMap, in series only and only if nothing changed above | tranmap.c:909-914 (fn MapMerge) | tranmap.rs:589-610 (fn map_merge) | architecture | ported |
| 15 | Require the higher neighbor to be a TranMap | tranmap.c:915-918 (fn MapMerge) | tranmap.rs:593-595 (fn map_merge) | architecture | ported |
| 16 | Take the higher TranMap's components, restoring their construction Invert values | tranmap.c:919-932 (fn MapMerge) | tranmap.rs:307-315 (fn merge_with_higher) | architecture | ported |
| 17 | Resolve which component gives the forward and which the inverse transformation of the lower TranMap, honoring its applied direction | tranmap.c:933-946 (fn MapMerge) | tranmap.rs:293-304 (fn merge_with_higher) | architecture | ported |
| 18 | Do the same for the higher TranMap | tranmap.c:947-958 (fn MapMerge) | tranmap.rs:306-315 (fn merge_with_higher) | architecture | ported |
| 19 | Compose the two forward Mappings into a series CmpMap and simplify it | tranmap.c:959-963 (fn MapMerge) | tranmap.rs:323-325 (fn merge_with_higher) | architecture | ported |
| 20 | Do the same for the two inverse Mappings | tranmap.c:964-967 (fn MapMerge) | tranmap.rs:327-331 (fn merge_with_higher) | architecture | ported |
| 21 | Take the merge only if either composition actually simplified | tranmap.c:968-971 (fn MapMerge) | tranmap.rs:339-342 (fn merge_with_higher) | architecture | ported |
| 22 | Construct a new TranMap from the two simplified compositions | tranmap.c:972-978 (fn MapMerge) | tranmap.rs:344-345 (fn merge_with_higher) | architecture | ported |
| 23 | Free resources and re-instate the higher TranMap's component Invert values | tranmap.c:979-989 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped and nothing was mutated |
| 24 | Replace the first of the pair with the merged TranMap and set its invert flag | tranmap.c:990-996 (fn MapMerge) | tranmap.rs:600 (fn map_merge) | architecture | ported |
| 25 | Annul the second and shuffle the rest down, clearing the vacated slot | tranmap.c:997-1008 (fn MapMerge) | tranmap.rs:600 (fn map_merge) | architecture | ported |
| 26 | Decrement the Mapping count and return the index of the first modified element | tranmap.c:1009-1016 (fn MapMerge) | tranmap.rs:601 (fn map_merge) | architecture | ported |
| 27 | Re-instate the nominated TranMap's component Invert values | tranmap.c:1017-1020 (fn MapMerge) | -- | ceremony | n/a: nothing was mutated, so nothing is restored |
| 28 | Clear the result value if an error occurred | tranmap.c:1021-1023 (fn MapMerge) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 29 | Return the result | tranmap.c:1024-1025 (fn MapMerge) | tranmap.rs:610 (fn map_merge) | ceremony | ported |

## Rows 6 and 10 to 12 — all three self-simplification cases are one either/or

C's three cases are mutually exclusive and ordered: an inverted TranMap is
normalized and nothing else is tried; otherwise the components are simplified;
otherwise, and only when both are defined in both directions, the
equal-components collapse is attempted. `reduced_on_own` keeps that order and the
early returns that make it exclusive (`tranmap.rs:358-428 (fn reduced_on_own)`), so a nominated
TranMap reaches the same case C does.

Case 1 reads the applied inversion from the list (`ctx.entry(where_).1`), which
is C's `(*invert_list)[where]`, not the object's own flag: the list holds every
entry in its forward state, so the nominated TranMap is not itself inverted.

## Row 17 — which component is forward depends on the applied direction

A TranMap holds one Mapping for each direction, so its applied inversion decides
which is which. C resolves that before composing (`tranmap.c:933-958 (fn MapMerge)`) and the
port does the same at `tranmap.rs:293-315 (fn merge_with_higher)`. Composing without resolving it would
pair a forward component with an inverse one.

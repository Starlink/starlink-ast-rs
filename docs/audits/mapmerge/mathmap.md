# `MapMerge` audit — MathMap

C source: reference/starlink-ast/src/mathmap.c
Rust: crates/starlink-ast/src/mappings/mathmap/mod.rs
Audited: 2026-08-24 against pin d0346c0d
Citations: verified against pin f814383a
Extension points: classified

Uncited C steps:
- mathmap.c:4169 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step

C's body runs `mathmap.c:4192-4345 (fn MapMerge)` and does one thing: cancel a MathMap against
the MathMap that immediately follows it in series, when the two are inverses of
each other and both permit the cancellation, replacing the pair with a UnitMap.
There is no replace-with-simpler step and no lower-neighbor case.

`MathMap::map_merge` (`mathmap/mod.rs:798-809 (fn map_merge)`) calls `default_map_merge`
(`mappings/simplify.rs:1759-1852 (fn default_map_merge)`), whose neighbor attempt reaches
`MathMap::try_merge` (`mathmap/mod.rs:840-913 (fn try_merge)`).

The last row is not part of `MapMerge` but of the rule that governs it: an
attribute setter whose value feeds the class's own `MapMerge` must discard the
simplified record.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned result to -1 | mathmap.c:4192-4193 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 2 | Check the global error status and bail out | mathmap.c:4195-4196 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Initialize the locals to silence uninitialized-variable warnings | mathmap.c:4198-4208 (fn MapMerge) | -- | ceremony | n/a: Rust locals are bound where they are computed, so none can be read before assignment |
| 4 | MathMaps are only worth simplifying in series | mathmap.c:4210-4211 (fn MapMerge) | mathmap/mod.rs:847-849 (fn try_merge) | architecture | ported |
| 5 | Take the nominated index and the one after it, and check that a Mapping exists there | mathmap.c:4213-4220 (fn MapMerge) | mappings/simplify.rs:1760-1764 (fn default_map_merge) | architecture | ported |
| 6 | Check that both Mappings are of class MathMap | mathmap.c:4222-4229 (fn MapMerge) | mathmap/mod.rs:850 (fn try_merge) | architecture | ported |
| 7 | Obtain pointers to the two MathMaps and their associated invert flags | mathmap.c:4231-4237 (fn MapMerge) | mappings/simplify.rs:1771-1772 (fn default_map_merge) | architecture | ported |
| 8 | Take SimpFI or SimpIF from each according to its invert flag, and require both to permit simplification | mathmap.c:4239-4246 (fn MapMerge) | mathmap/mod.rs:852-866 (fn try_merge) | architecture | ported |
| 9 | Compare the first MathMap's effective input count with the second's effective output count | mathmap.c:4248-4261 (fn MapMerge) | mathmap/mod.rs:868-873 (fn try_merge) | architecture | ported |
| 10 | Compare the first's effective number of forward functions with the second's effective number of inverse functions | mathmap.c:4263-4274 (fn MapMerge) | mathmap/mod.rs:886-888 (fn try_merge) | architecture | ported |
| 11 | Compare the two sets of function strings, forward of the first against inverse of the second | mathmap.c:4276-4289 (fn MapMerge) | mathmap/mod.rs:875-891 (fn try_merge) | architecture | ported |
| 12 | Repeat that comparison for the inverse of the first against the forward of the second | mathmap.c:4291-4306 (fn MapMerge) | mathmap/mod.rs:893-909 (fn try_merge) | architecture | ported |
| 13 | If the two can be merged, create a UnitMap as the replacement | mathmap.c:4308-4311 (fn MapMerge) | mathmap/mod.rs:911-912 (fn try_merge) | architecture | ported |
| 14 | Annul the pointers to the two original MathMaps | mathmap.c:4313-4316 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 15 | Store the UnitMap in place of the first of the pair, with a cleared invert flag | mathmap.c:4318-4321 (fn MapMerge) | mappings/simplify.rs:1844-1849 (fn default_map_merge) | architecture | ported |
| 16 | Shuffle the following Mappings and invert flags down to close the gap | mathmap.c:4323-4328 (fn MapMerge) | mappings/simplify.rs:1849 (fn default_map_merge) | architecture | ported |
| 17 | Clear the final entry in each array | mathmap.c:4330-4332 (fn MapMerge) | -- | ceremony | n/a: the Rust list is a `Vec`, so removing the second of the pair shortens it; there is no vacated slot to clear |
| 18 | Decrement the Mapping count and return the index of the first modified element | mathmap.c:4334-4337 (fn MapMerge) | mappings/simplify.rs:1849-1850 (fn default_map_merge) | architecture | ported |
| 19 | Clear the returned value if an error occurred | mathmap.c:4341-4342 (fn MapMerge) | -- | ceremony | n/a: an error is an `Err`, not a value that has to be scrubbed on the way out |
| 20 | Return the result | mathmap.c:4344-4345 (fn MapMerge) | mathmap/mod.rs:808 (fn map_merge) | ceremony | ported |
| 21 | Setting or clearing Seed, SimpFI or SimpIF clears the simplified record | mathmap.c:5827-5840 (fn astMAKE_CLEAR1), mathmap.c:5912-5919 (fn astMAKE_CLEAR1), mathmap.c:5987-5994 (fn astMAKE_CLEAR1) | mathmap/mod.rs:463-473 (fn set_simp_fi), mathmap/mod.rs:497-533 (fn set_simp_if), mathmap/mod.rs:559-574 (fn set_seed), mathmap/mod.rs:586-590 (fn clear_seed) | ceremony | ported |

## Row 8 — the flag pairing is asymmetric

C reads `SimpIF` from the first MathMap when its invert flag is set and `SimpFI`
when it is clear, and the *opposite* pair from the second
(`mathmap.c:4242-4245 (fn MapMerge)`). The two attributes say which composition order the
author certified as cancelling, so which one applies depends on the side of the
pair as well as the direction. `mathmap/mod.rs:852-862 (fn try_merge)` keeps both halves of that
pairing.

## Row 13 — one UnitMap, not the pair of them

C replaces the first entry with the UnitMap and closes the gap, so the pair
becomes a single Mapping. `MathMap::try_merge` returns that one Mapping and
`default_map_merge` performs the same splice, which is why rows 15 to 18 all
point into the shared helper.

## A lone MathMap has no reduction of its own

Every rule above needs a neighbor. `mathmap.c` has no `Simplify` vtab slot, so
a MathMap on its own is returned unchanged, and the base `Simplify` reaches this
`MapMerge` by nominating it in a list of one (`mapping.c:17038-17050 (fn Simplify)`). The port
matches that by implementing `map_merge` and leaving `Mapping::simplified` at its
default, which means a lone MathMap can never be stamped as simplified in
isolation.

## The upper neighbor only

C never looks at the Mapping *before* the nominated one: `imap1 = where` and
`imap2 = imap1 + 1` (`mathmap.c:4216-4218 (fn MapMerge)`). The lower-neighbor case is covered
by the driver instead, which nominates every element of the list in turn, so the
pair `(where-1, where)` is examined when `where-1` is nominated.
`default_map_merge` does additionally offer the reversed pair to the second
Mapping's own `try_merge` (`mappings/simplify.rs:1783-1792 (fn default_map_merge)`), which for two MathMaps asks
the same question with the roles swapped; it reaches the same fixed point,
because the SimpFI / SimpIF pairing in row 8 is what decides the answer either
way.

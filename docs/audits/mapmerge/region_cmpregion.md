# `Simplify` / `GetDefUnc` audit — CmpRegion

C source: reference/starlink-ast/src/cmpregion.c
Rust: crates/starlink-ast/src/regions/cmpregion.rs
Audited: 2026-09-03 against pin 3e60abaa
Citations: verified against pin 591b351c
Extension points: classified

Uncited C steps:
- cmpregion.c:3585 (fn Simplify) — `Local Variables:` is the local-variable declaration block, not a step
- cmpregion.c:1149 (fn GetDefUnc) — `Local Variables:` is the local-variable declaration block, not a step

Two C bodies. `Simplify` (`cmpregion.c:3605-3810 (fn Simplify)`) calls the parent,
simplifies the two component Regions, and then works through the ways a boolean
combination of two Regions collapses: a null or infinite component, no overlap
under AND, a negation pair under OR, identical components, and one component
contained in the other. `GetDefUnc` (`cmpregion.c:1153-1184 (fn GetDefUnc)`) takes the
default uncertainty from whichever component carries an explicit one.

The Rust counterparts are `simplified` (`cmpregion.rs:1841-2009 (fn simplified)`) and
`get_def_unc` (`cmpregion.rs:1595-1607 (fn get_def_unc)`).

CmpRegion has no `MapMerge` of its own; it takes the Region base implementation.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned pointer | cmpregion.c:3605-3607 (fn Simplify) | -- | ceremony | n/a: the Rust signature returns `AstResult<(DynMapping, bool)>`, so there is no pointer to pre-set |
| 2 | Check the global error status and bail out | cmpregion.c:3608-3610 (fn Simplify) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Invoke the parent Region simplify, which simplifies the encapsulated FrameSet and uncertainty, giving a Region in the current Frame | cmpregion.c:3611-3617 (fn Simplify) | cmpregion.rs:1846-1848 (fn simplified) | architecture | ported |
| 4 | Note whether that simplified, by comparing the returned pointer with the supplied one | cmpregion.c:3618-3622 (fn Simplify) | cmpregion.rs:1849 (fn simplified) | architecture | ported |
| 5 | Initialize the base-Frame candidate to "not produced" | cmpregion.c:3623-3630 (fn Simplify) | cmpregion.rs:1886 (fn simplified) | architecture | ported |
| 6 | Get the component Regions, how they should be combined, and the Negated values they should be used with, all in the base Frame | cmpregion.c:3631-3637 (fn Simplify) | cmpregion.rs:1860 (fn simplified) | architecture | ported |
| 7 | Where the first component does not carry its required `Negated` value, use its negation instead | cmpregion.c:3638-3646 (fn Simplify) | cmpregion.rs:1864-1866 (fn simplified) | architecture | ported |
| 8 | The same for the second component | cmpregion.c:3647-3655 (fn Simplify) | cmpregion.rs:1867-1869 (fn simplified) | architecture | ported |
| 9 | Simplify each of the two components | cmpregion.c:3656-3659 (fn Simplify) | cmpregion.rs:1872-1875 (fn simplified) | architecture | ported |
| 10 | Note whether either component simplified, keeping any earlier flag | cmpregion.c:3660-3662 (fn Simplify) | cmpregion.rs:1880-1882 (fn simplified) | architecture | ported |
| 11 | A null or infinite component can be excluded from the result | cmpregion.c:3663-3666 (fn Simplify) | cmpregion.rs:1890-1892 (fn simplified) | architecture | ported |
| 12 | Separate the null component from the other one, which stays valid when both are null | cmpregion.c:3667-3676 (fn Simplify) | cmpregion.rs:1895-1899 (fn simplified) | architecture | ported |
| 13 | An un-negated null component: under AND the result is null in the other Region's Frame, under OR it is the other Region | cmpregion.c:3677-3692 (fn Simplify) | cmpregion.rs:1901-1912 (fn simplified) | architecture | ported |
| 14 | A negated (infinite) component: under AND the result is the other Region, under OR it is infinite | cmpregion.c:3693-3709 (fn Simplify) | cmpregion.rs:1913-1925 (fn simplified) | architecture | ported |
| 15 | Flag that simplification took place | cmpregion.c:3710-3712 (fn Simplify) | cmpregion.rs:1926 (fn simplified) | architecture | ported |
| 16 | With neither component null or infinite, take the overlap between them as the grounds for removing one or both | cmpregion.c:3713-3718 (fn Simplify) | cmpregion.rs:1930-1931 (fn simplified) | architecture | ported |
| 17 | No overlap, or exact negation, combined with AND: the result is null | cmpregion.c:3719-3725 (fn Simplify) | cmpregion.rs:1935-1938 (fn simplified) | architecture | ported |
| 18 | One component the negation of the other, combined with OR: the result is infinite, written as a negated null Region | cmpregion.c:3726-3733 (fn Simplify) | cmpregion.rs:1942-1945 (fn simplified) | architecture | ported |
| 19 | The two components are identical | cmpregion.c:3734-3737 (fn Simplify) | cmpregion.rs:1948 (fn simplified) | architecture | ported |
| 20 | Under AND or OR, identical components collapse to either one | cmpregion.c:3738-3748 (fn Simplify) | cmpregion.rs:1949-1950 (fn simplified) | architecture | ported |
| 21 | The first component lies inside the second: AND keeps the first, OR keeps the second | cmpregion.c:3749-3755 (fn Simplify) | cmpregion.rs:1954-1961 (fn simplified) | architecture | ported |
| 22 | The second lies inside the first: AND keeps the second, OR keeps the first | cmpregion.c:3756-3762 (fn Simplify) | cmpregion.rs:1964-1971 (fn simplified) | architecture | ported |
| 23 | Otherwise build a new CmpRegion from the simplified components, but only where something simplified; leaving the base-Frame candidate unset makes the parent-simplified copy the answer | cmpregion.c:3763-3775 (fn Simplify) | cmpregion.rs:1974-1984 (fn simplified) | architecture | ported |
| 24 | Something simplified: use the base-Frame candidate if there is one, mapping it into the current Frame with the parent FrameSet's base-to-current Mapping, otherwise use the parent-simplified copy | cmpregion.c:3776-3792 (fn Simplify) | cmpregion.rs:1991-2002 (fn simplified) | architecture | ported |
| 25 | Nothing simplified: return a clone of the supplied Region | cmpregion.c:3793-3797 (fn Simplify) | cmpregion.rs:1991-1993 (fn simplified) | architecture | ported |
| 26 | Free the component and parent-simplified pointers | cmpregion.c:3798-3804 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 27 | Annul the result if an error occurred | cmpregion.c:3805-3807 (fn Simplify) | -- | ceremony | n/a: an error is a `Result::Err`, and owned values are dropped |
| 28 | Return the result | cmpregion.c:3808-3810 (fn Simplify) | cmpregion.rs:2004 (fn simplified) | ceremony | ported |
| 29 | Initialize the returned pointer | cmpregion.c:1153-1155 (fn GetDefUnc) | -- | ceremony | n/a: the Rust signature returns `AstResult<DynRegion>`, so there is no pointer to pre-set |
| 30 | Check the global error status and bail out | cmpregion.c:1156-1158 (fn GetDefUnc) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 31 | Get a pointer to the CmpRegion structure | cmpregion.c:1159-1161 (fn GetDefUnc) | -- | ceremony | n/a: `&self` is already the CmpRegion |
| 32 | Where the first component has a non-default uncertainty, take it as the CmpRegion's default; an uncertainty's current Frame is the CmpRegion's base Frame | cmpregion.c:1162-1168 (fn GetDefUnc) | cmpregion.rs:1596-1597 (fn get_def_unc) | architecture | ported |
| 33 | Otherwise, where the second component has a non-default uncertainty, take that | cmpregion.c:1169-1173 (fn GetDefUnc) | cmpregion.rs:1598-1599 (fn get_def_unc) | architecture | ported |
| 34 | Otherwise defer to the parent method | cmpregion.c:1174-1178 (fn GetDefUnc) | cmpregion.rs:1600-1601 (fn get_def_unc) | architecture | ported |
| 35 | Return NULL if an error occurred | cmpregion.c:1179-1181 (fn GetDefUnc) | -- | ceremony | n/a: an error is a `Result::Err`, and owned values are dropped |
| 36 | Return the required pointer | cmpregion.c:1182-1184 (fn GetDefUnc) | -- | ceremony | n/a: the chosen branch is the tail expression of the `if`/`else if`/`else`, so there is no separate return |

## Rows 4 and 10 — the flag is set by comparing values, not pointers

C decides both times by pointer identity: `newc != this_mapping` at
`cmpregion.c:3621 (fn Simplify)` and `sreg1 != reg1 || sreg2 != reg2` at
`cmpregion.c:3661 (fn Simplify)`, each true whenever `astSimplify` returned a new
object rather than a clone. Owned values have no such identity, so the port
compares structurally (`cmpregion.rs:1849 (fn simplified)` and
`cmpregion.rs:1880-1882 (fn simplified)`). That is the stricter test: a
simplification that produced an equal value would set C's flag and not the
port's. Both flags then feed only the choice between a rebuilt Region and a clone
of the input, so the stricter reading cannot lose a reduction — it can only
decline to announce one that changed nothing.

## Rows 5, 23 and 24 — two candidate results, in two Frames

C carries two pointers: `newb`, a Region in the parent's *base* Frame, and
`newc`, one in the current Frame. Which it returns depends on which was produced,
and a base-Frame result has to be mapped into the current Frame first. The port
keeps both candidates for the same reason (`cmpregion.rs:1886 (fn simplified)` and
`cmpregion.rs:1995-2002 (fn simplified)`); collapsing them to one would return a Region
defined in the wrong Frame for whichever branch produced it.

## Rows 6 to 8 — the required Negated value is not the stored one

`GetRegions` (`cmpregion.c:1002 (fn GetRegions)`) returns the Negated value each
component *should* be used with, which need not be the value the component
stores: a negated CmpRegion is rewritten by De Morgan, swapping AND for OR and
toggling both component flags. C substitutes the negation of the component where
the two disagree, and the port does the same (`cmpregion.rs:1864-1869 (fn simplified)`)
before any of the overlap tests — otherwise every subsequent test would be asking
about the wrong region.

C reads the components from `newc`, the parent-simplified copy, rather than from
the supplied Region; the port reads them from `self`
(`cmpregion.rs:1860 (fn simplified)`). The two agree because the parent
`Simplify` (`region.c:11422 (fn Simplify)`) rewrites only the encapsulated FrameSet and
the uncertainty, and `newc` holds deep copies of the components either way.

## Rows 13, 14 and 20 — C's unknown-operator error has nowhere to arise

Each of these three branches ends in an `else` that raises `AST__INTER` for an
operator that is neither AND nor OR (`cmpregion.c:3686 (fn Simplify)`,
`cmpregion.c:3702 (fn Simplify)`, `cmpregion.c:3742 (fn Simplify)`), because C stores the
operator as an `int`. The port's `CmpOperator` has exactly the two variants, so
the `match` arms are exhaustive and there is no third case to report. Nothing is
dropped: the error was C's guard against a value the Rust type cannot hold.

## Row 18 — why the negation test is restricted

C notes that "one component is the negation of the other" is only recognized in
the OR case. The port keeps that restriction rather than generalising it, which
is the negative-control side of this rule: an AND of a Region and its negation is
null, and that is reached by row 17's no-overlap test instead, whose guard admits
the negation code alongside the no-overlap one
(`cmpregion.rs:1935 (fn simplified)`).

## Row 24 — the mapped result is returned as it stands

`astMapRegion` (`region.c:5518 (fn MapRegion)`) re-expresses the base-Frame candidate
in the current Frame by adding the Mapping and Frame to a copy of its FrameSet.
C returns that copy directly (`cmpregion.c:3785 (fn Simplify)`) without simplifying it
again, and the port matches (`cmpregion.rs:1996 (fn simplified)`). This is the point
where a second `astSimplify` would be easy to add and wrong: the components were
already simplified at row 9, the base-to-current Mapping was already simplified
by the parent at row 3, and re-simplifying the assembled Region would let a
class-level conversion — a Box becoming a Polygon, say — run one step further
than C runs it, changing the dump.

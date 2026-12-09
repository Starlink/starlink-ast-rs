# `Simplify` / `GetDefUnc` audit — Region base class

C source: reference/starlink-ast/src/region.c
Rust: crates/starlink-ast/src/regions/mod.rs
Audited: 2026-09-03 against pin 3e60abaa
Citations: verified against pin 8f08a9bd
Extension points: classified

Uncited C steps:
- region.c:11464 (fn Simplify) — `Local Variables:` is the local-variable declaration block, not a step
- region.c:3661 (fn GetDefUnc) — `Local Variables:` is the local-variable declaration block, not a step

Two C bodies, both generic drivers every Region subclass reaches through the
vtab: `Simplify` (`region.c:11494-11703 (fn Simplify)`), which simplifies the
encapsulated FrameSet and then the uncertainty Region if that stays stable
across the Region's extent; and `GetDefUnc`
(`region.c:3671-3726 (fn GetDefUnc)`), the default uncertainty.

The Rust counterparts are `parent_region_simplify`
(`regions/mod.rs:1958-2074 (fn parent_region_simplify)`) — which every concrete
Region's `simplified` calls first, matching C where every subclass `Simplify`
calls the parent — and `default_bounding_box_unc`
(`regions/mod.rs:1400-1427 (fn default_bounding_box_unc)`) behind `get_def_unc`
(`regions/mod.rs:1437 (fn get_def_unc)`).

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the returned pointer | region.c:11494-11496 (fn Simplify) | -- | ceremony | n/a: the Rust returns `Option<DynRegion>`, `None` meaning nothing changed |
| 2 | Check the global error status and bail out | region.c:11497-11499 (fn Simplify) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Obtain a pointer to the Region structure | region.c:11500-11502 (fn Simplify) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | Take a deep copy of the supplied Region, so the returned pointer differs from the supplied one when anything simplifies | region.c:11503-11507 (fn Simplify) | regions/mod.rs:1961 (fn parent_region_simplify) | architecture | ported |
| 5 | Simplify the encapsulated FrameSet, noting whether any simplification took place | region.c:11508-11512 (fn Simplify) | regions/mod.rs:1969-1974 (fn parent_region_simplify) | architecture | ported |
| 6 | If so, annul the existing FrameSet and use the simpler one | region.c:11513-11519 (fn Simplify) | regions/mod.rs:1972-1973 (fn parent_region_simplify) | architecture | ported |
| 7 | A default uncertainty is simplified by deleting it, since it is regenerated on demand from the simplified Region | region.c:11520-11524 (fn Simplify) | -- | ceremony | n/a: C annuls its cached `defunc`; the port caches nothing, so `get_def_unc` already regenerates the default from whatever the Region now is |
| 8 | An uncertainty supplied explicitly is simplified in place instead | region.c:11525-11528 (fn Simplify) | regions/mod.rs:1979 (fn parent_region_simplify) | architecture | ported |
| 9 | Obtain the Region's uncertainty | region.c:11529-11531 (fn Simplify) | regions/mod.rs:1981 (fn parent_region_simplify) | architecture | ported |
| 10 | Get the base->current Mapping from `this` | region.c:11532-11534 (fn Simplify) | regions/mod.rs:1984-1986 (fn parent_region_simplify) | architecture | ported |
| 11 | Where that Mapping has different numbers of inputs and outputs — a PermMap taking a slice through a Region — the uncertainty has to be centered on the slice | region.c:11535-11541 (fn Simplify) | regions/mod.rs:1994 (fn parent_region_simplify) | architecture | ported |
| 12 | Get the current center of the uncertainty in its current Frame, which is the base Frame of `this` | region.c:11542-11545 (fn Simplify) | regions/mod.rs:1995 (fn parent_region_simplify) | architecture | ported |
| 13 | Store that center in a PointSet so it can be transformed | region.c:11546-11550 (fn Simplify) | regions/mod.rs:1997 (fn parent_region_simplify) | architecture | ported |
| 14 | Transform it into the current Frame of `this` and then back into the base Frame | region.c:11551-11555 (fn Simplify) | regions/mod.rs:1998-1999 (fn parent_region_simplify) | architecture | ported |
| 15 | Re-center the uncertainty at that position | region.c:11556-11558 (fn Simplify) | regions/mod.rs:2000-2001 (fn parent_region_simplify) | architecture | ported |
| 16 | Free the PointSets | region.c:11559-11564 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 17 | Free the center array and the Mapping pointer | region.c:11565-11567 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 18 | Try simplifying the uncertainty, proceeding only if it changed | region.c:11568-11572 (fn Simplify) | regions/mod.rs:2010-2011 (fn parent_region_simplify) | architecture | ported |
| 19 | A simplifiable uncertainty means its base->current Mapping is linear enough for the shape to survive the transformation, but that has been tested only at the uncertainty's center; it has to hold across the whole of `this`, which is what re-centring at opposite corners of a test box measures | region.c:11573-11587 (fn Simplify) | regions/mod.rs:2012-2014 (fn parent_region_simplify) | architecture | ported |
| 20 | Note the original base-Frame center of the simplified uncertainty | region.c:11588-11590 (fn Simplify) | regions/mod.rs:2015 (fn parent_region_simplify) | architecture | ported |
| 21 | Take the base-Frame axis count and allocate the test-box bounds | region.c:11591-11595 (fn Simplify) | regions/mod.rs:2016 (fn parent_region_simplify) | architecture | ported |
| 22 | Where `this` is bounded, use its base-Frame bounding box as the test box | region.c:11596-11600 (fn Simplify) | regions/mod.rs:2021-2022 (fn parent_region_simplify) | architecture | ported |
| 23 | Otherwise center the test box on the uncertainty's own center, sized from the uncertainty's bounding box | region.c:11601-11612 (fn Simplify) | regions/mod.rs:2024-2033 (fn parent_region_simplify) | architecture | ported |
| 24 | Re-center the uncertainty at the test box's lower bounds, which are in the base Frame of `this` and so the current Frame of `sunc` | region.c:11613-11616 (fn Simplify) | regions/mod.rs:2038 (fn parent_region_simplify) | architecture | ported |
| 25 | Take the bounding box of the re-centered uncertainty within its current Frame | region.c:11617-11622 (fn Simplify) | regions/mod.rs:2039 (fn parent_region_simplify) | architecture | ported |
| 26 | Re-center the uncertainty at the test box's upper bounds | region.c:11623-11626 (fn Simplify) | regions/mod.rs:2043 (fn parent_region_simplify) | architecture | ported |
| 27 | Take its bounding box again | region.c:11627-11631 (fn Simplify) | regions/mod.rs:2044 (fn parent_region_simplify) | architecture | ported |
| 28 | Get a pointer to the base Frame of `this` | region.c:11632-11634 (fn Simplify) | -- | ceremony | n/a: C fetches `bfrm` here and annuls it at `region.c:11675 (fn Simplify)` without ever reading it |
| 29 | Initialize the `ok` flag to indicate the simplified uncertainty should not be used | region.c:11635-11638 (fn Simplify) | -- | ceremony | n/a: the flag starts at zero only to cover the error path, and there is no ambient status here to fail |
| 30 | Check pointers can be referenced safely | region.c:11639-11641 (fn Simplify) | -- | ceremony | n/a: a failed step is an `Err`, so the code below it does not run |
| 31 | Now indicate that the simplified uncertainty should be used | region.c:11642-11644 (fn Simplify) | regions/mod.rs:2049 (fn parent_region_simplify) | architecture | ported |
| 32 | Loop round all axes of the base Frame of `this` | region.c:11645-11647 (fn Simplify) | regions/mod.rs:2050 (fn parent_region_simplify) | architecture | ported |
| 33 | Get the width of the two bounding boxes on this axis | region.c:11648-11651 (fn Simplify) | regions/mod.rs:2051-2052 (fn parent_region_simplify) | architecture | ported |
| 34 | Reject the simplified uncertainty where the widths differ by more than the arbitrary figure C calls 0.1% | region.c:11652-11662 (fn Simplify) | regions/mod.rs:2053-2056 (fn parent_region_simplify) | architecture | ported |
| 35 | Reinstate the original base-Frame center of the simplified uncertainty | region.c:11663-11665 (fn Simplify) | regions/mod.rs:2060-2062 (fn parent_region_simplify) | architecture | ported |
| 36 | Free the center and bounds arrays and the base Frame pointer | region.c:11666-11675 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 37 | Where it can be used, record a simplification and store the new uncertainty | region.c:11676-11683 (fn Simplify) | regions/mod.rs:2066-2069 (fn parent_region_simplify) | architecture | ported |
| 38 | Free the uncertainty pointers | region.c:11684-11688 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 39 | Return the new Region if anything simplified, otherwise a clone of the supplied pointer | region.c:11689-11697 (fn Simplify) | regions/mod.rs:2073 (fn parent_region_simplify) | architecture | ported |
| 40 | Annul the returned pointer if an error occurred | region.c:11698-11700 (fn Simplify) | -- | ceremony | n/a: an error is a `Result::Err` |
| 41 | Return the result | region.c:11701-11703 (fn Simplify) | regions/mod.rs:2073 (fn parent_region_simplify) | ceremony | ported |
| 42 | Initialize the returned pointer | region.c:3671-3673 (fn GetDefUnc) | -- | ceremony | n/a: the Rust returns `AstResult<DynRegion>`, so there is no pointer to pre-clear |
| 43 | Check the global error status and bail out | region.c:3674-3676 (fn GetDefUnc) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 44 | Get a pointer to the base Frame of the supplied Region | region.c:3677-3679 (fn GetDefUnc) | regions/mod.rs:1403 (fn default_bounding_box_unc) | architecture | ported |
| 45 | Get the number of base-Frame axes | region.c:3680-3682 (fn GetDefUnc) | regions/mod.rs:1402 (fn default_bounding_box_unc) | architecture | ported |
| 46 | Get the base-Frame bounding box through `astRegBaseBox2`, so the un-negated assumption reaches the component Regions of a Prism or CmpRegion | region.c:3683-3692 (fn GetDefUnc) | regions/mod.rs:1401 (fn default_bounding_box_unc) | architecture | ported |
| 47 | Create a Box covering 1.0E-6 of that bounding box, centered on its center, with an unbounded axis contributing zero and a degenerate axis a half-width scaled from its center | region.c:3693-3715 (fn GetDefUnc) | regions/mod.rs:1404-1426 (fn default_bounding_box_unc) | architecture | ported |
| 48 | Free the base Frame pointer and the bounds arrays | region.c:3716-3720 (fn GetDefUnc) | -- | ceremony | n/a: owned values are dropped |
| 49 | Return NULL if an error occurred | region.c:3721-3723 (fn GetDefUnc) | -- | ceremony | n/a: an error is a `Result::Err` |
| 50 | Return the required pointer | region.c:3724-3726 (fn GetDefUnc) | regions/mod.rs:1426 (fn default_bounding_box_unc) | ceremony | ported |

## Rows 21 and 45 — the axis count comes from the box

C asks for the base-Frame axis count directly: `astGetNin( this->frameset )` in
`Simplify` (`region.c:11592 (fn Simplify)`) and `astGetNaxes( bfrm )` in
`GetDefUnc` (`region.c:3681 (fn GetDefUnc)`), each followed by an `astMalloc` of
that many doubles. The port takes the count from the bounding box it already
holds — one bound per base-Frame axis — and its owned vectors need no separate
allocation step, so C's two lines become one in each body.

## Row 34 — the tolerance is C's, and C's comment understates it

C rejects the simplified uncertainty when
`|w1 - w2| > 0.005 * (|w1| + |w2|)`
(`region.c:11656 (fn Simplify)`). Its own comment calls that 0.1% and adds that
the figure is arbitrary; 0.005 of the sum of two widths is nearer 0.5% of their
mean. The port uses `0.005` and records both the constant and C's wording, so
the arithmetic follows C rather than C's comment.

## Row 47 — the guard has to test the two bounds asymmetrically

C skips an axis whose upper bound is `+DBL_MAX` or whose lower bound is
`-DBL_MAX` (`region.c:3701 (fn GetDefUnc)`), setting both output bounds to zero.
`is_bad(v)` is `v == BAD_VALUE || !v.is_finite()`
(`mappings/helpers/mod.rs:20-22 (fn is_bad)`) with `BAD_VALUE == -f64::MAX`, so
an `is_bad` test on its own covers only the lower half; `+f64::MAX` is an
ordinary finite number and takes the bounded branch, where it earns a half-width
of about `0.5e-6 * f64::MAX`.

The port carries C's test in the same asymmetric form
(`regions/mod.rs:1410 (fn default_bounding_box_unc)`). A magnitude test would
diverge for `lbnd == +DBL_MAX`, where C is bounded.

## Row 11 — re-centring is what makes a sliced Region's uncertainty usable

When the base->current Mapping has unequal input and output counts — a PermMap
taking a slice through a Region — the uncertainty must be re-centered inside the
Region's extent before it is simplified, or the stability test measures it
somewhere the Region does not reach. C does that by transforming the uncertainty
center into the current Frame and back, and the port does the same.

## Row 23 — the fallback test box is the uncertainty's own width

C's comment calls this box "100 times the size of the uncertainty region", but
the arithmetic sets `delta` to half the width of the uncertainty's bounding box
and then spans `centre ± delta` (`region.c:11606-11610 (fn Simplify)`), which is
that bounding box's width exactly. The port mirrors the arithmetic. The
consequence matters: for an unbounded Region the stability test moves the
uncertainty by one of its own widths rather than a hundred, so it is a weaker
test than C's comment describes — and a Region that passes here in C passes here
in the port for the same reason.

C also indexes `orig_cen` directly in that loop, relying on every uncertainty
Region having a center. `reg_centre_query` returns an `Option`, and the port
falls back to zeros (`regions/mod.rs:2025 (fn parent_region_simplify)`) where it
is `None` — unreachable for the bounded uncertainty Regions this branch handles,
and a defined result rather than a null dereference if it ever were not.

## Row 22 — the test box is the base-Frame box, not the current-Frame one

C takes the bounded branch's test box from `astRegBaseBox`
(`region.c:11599 (fn Simplify)`) and the unbounded branch's from
`astGetRegionBounds` (`region.c:11605 (fn Simplify)`). The two are different
boxes: the first is in the Region's base Frame, the second in the current Frame
of `sunc`, which is the base Frame of `this`. Both branches therefore produce
bounds in the base Frame of `this`, which is what rows 24 and 26 then pass to
`astRegCentre` with `AST__CURRENT`. The port keeps the same split —
`region_base_box` in the bounded branch, `get_region_bounds` in the other — so
the two Frames cannot be confused by a reader who sees only one branch.

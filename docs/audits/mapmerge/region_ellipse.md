# `Simplify` audit — Ellipse

C source: reference/starlink-ast/src/ellipse.c
Rust: crates/starlink-ast/src/regions/ellipse.rs
Audited: 2026-09-02 against pin 3e60abaa
Citations: verified against pin 591b351c
Extension points: classified

Uncited C steps:
- ellipse.c:1964 (fn Simplify) — `Local Variables:` is the local-variable declaration block, not a step

Ellipse has no `MapMerge`; C gives it a `Simplify` body
(`ellipse.c:1980-2085 (fn Simplify)`) that calls the parent `Region::Simplify` and then
tries to re-express the ellipse in its current Frame. It fits a Circle to a
boundary mesh first — an ellipse can transform into a circle — and falls back to
fitting an Ellipse in two dimensions, adopting a fit only when `astRegPins`
places every mesh point on the fitted boundary.

`Ellipse::simplified` (`ellipse.rs:1357-1431 (fn simplified)`) is the port of it. The body
is Circle's with two differences: there is no UnitMap short-circuit, and both
branches count as a simplification. See `region_circle.md`.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialize the result | ellipse.c:1980-1982 (fn Simplify) | -- | ceremony | n/a: the Rust returns `AstResult<(DynMapping, bool)>`, so there is no sentinel to initialize |
| 2 | Check the global error status and bail out | ellipse.c:1983-1985 (fn Simplify) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Obtain a pointer to the supplied Region structure | ellipse.c:1986-1988 (fn Simplify) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | Invoke the parent Region Simplify, which simplifies the encapsulated FrameSet and the uncertainty | ellipse.c:1989-1992 (fn Simplify) | ellipse.rs:1357-1366 (fn simplified) | architecture | ported |
| 5 | Note that simplification took place if the parent returned a different pointer | ellipse.c:1993-1997 (fn Simplify) | ellipse.rs:1375 (fn simplified) | architecture | ported |
| 6 | Get the base-to-current Mapping, and attempt the re-definition whatever it is | ellipse.c:1998-2003 (fn Simplify) | ellipse.rs:1385-1388 (fn simplified) | architecture | ported |
| 7 | Get a mesh of points covering the Ellipse in its current Frame | ellipse.c:2004-2006 (fn Simplify) | ellipse.rs:1391-1392 (fn simplified) | architecture | ported |
| 8 | Get the uncertainty Region in the current Frame | ellipse.c:2007-2010 (fn Simplify) | ellipse.rs:1395 (fn simplified) | architecture | ported |
| 9 | Transform the center into the current Frame and copy its axis values out | ellipse.c:2011-2016 (fn Simplify) | ellipse.rs:1399-1402 (fn simplified) | architecture | ported |
| 10 | Clear `ok` if any transformed center axis is `AST__BAD` | ellipse.c:2017-2023 (fn Simplify) | ellipse.rs:1403 (fn simplified) | architecture | ported |
| 11 | Fit the best Circle through the mesh, or nothing if the center is bad | ellipse.c:2024-2027 (fn Simplify) | ellipse.rs:1408-1409 (fn simplified) | architecture | ported |
| 12 | Adopt that Circle, and record a simplification, if every mesh point falls on its boundary within the uncertainty | ellipse.c:2028-2036 (fn Simplify) | ellipse.rs:1410-1414 (fn simplified) | architecture | ported |
| 13 | Otherwise, in two dimensions, see whether an Ellipse can represent the mesh | ellipse.c:2037-2040 (fn Simplify) | ellipse.rs:1418-1420 (fn simplified) | architecture | ported |
| 14 | Discard the Circle and fit the best Ellipse through the mesh | ellipse.c:2041-2045 (fn Simplify) | ellipse.rs:1421 (fn simplified) | architecture | ported |
| 15 | See whether every mesh point falls on that Ellipse's boundary | ellipse.c:2046-2049 (fn Simplify) | ellipse.rs:1422 (fn simplified) | architecture | ported |
| 16 | If so, adopt the Ellipse and record a simplification | ellipse.c:2050-2056 (fn Simplify) | ellipse.rs:1424-1425 (fn simplified) | architecture | ported |
| 17 | Free the fitted Region | ellipse.c:2057-2060 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 18 | Free the transformed center, the center array, the mesh, the uncertainty and the Mapping | ellipse.c:2061-2066 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 19 | On simplification, overlay the supplied Region's attributes onto the result and return it | ellipse.c:2067-2074 (fn Simplify) | ellipse.rs:1428-1430 (fn simplified) | architecture | ported |
| 20 | Otherwise return a clone of the supplied Region | ellipse.c:2075-2079 (fn Simplify) | ellipse.rs:1432-1433 (fn simplified) | architecture | ported |
| 21 | Annul the returned pointer if an error occurred | ellipse.c:2080-2082 (fn Simplify) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be cleared alongside one |
| 22 | Return the result | ellipse.c:2083-2085 (fn Simplify) | ellipse.rs:1430 (fn simplified),1433 (fn simplified) | architecture | ported |

## Row 6 — no UnitMap short-circuit, and that is deliberate in C

Circle wraps the whole re-definition in `if( !astIsAUnitMap( map ) )`
(`circle.c:1875 (fn Simplify)`). Ellipse does not: it fetches the Mapping, uses it to
transform the center, and annuls it (`ellipse.c:2002 (fn Simplify)`, `ellipse.c:2065 (fn Simplify)`), but never
tests it. So an Ellipse whose base-to-current Mapping is a UnitMap still gets a
Circle fitted to its own mesh, and is replaced by that Circle if the fit holds —
which is the reduction an ellipse with equal axes should undergo, and the reason
C does not short-circuit here. The port mirrors it and says so at
`ellipse.rs:1373-1376 (fn simplified)`.

## Rows 12 and 13 — the second fit is reached only when the first was not adopted

C's structure is `if( circle fits ) { adopt } else if( ok && nc == 2 ) { fit an
ellipse }`, so a successful Circle ends the attempt. The port has two separate
`if` blocks rather than a chain, and carries `adopted`
(`ellipse.rs:1399 (fn simplified)`,1098) to reproduce the `else`. The distinction matters:
without it, a mesh that both a Circle and an Ellipse fit would be replaced by the
Ellipse, and C replaces it by the Circle.

The Circle branch also requires `ok`, which C gets for free — `newreg` is `NULL`
when `ok` is clear, so its `if( newreg && … )` cannot fire. The port tests `ok`
explicitly (`ellipse.rs:1400 (fn simplified)`) because `best_circle` is only called inside
that test.

## Row 9 — the center is transformed through the simplified Mapping

As in `region_circle.md`: C transforms the *supplied* Region's points through its
original Mapping, the port transforms the parent-simplified copy's points through
the copy's Mapping. The parent alters neither the points nor the base Frame, so
the two agree.

# Validation of the astAddRegion boundary descent (Starlink/ast PR 124)

Date: 2026-12-06.

Captured from Starlink/ast `380ff80f`, the head of pull request 124, against the pin `82aabf65`.

## Findings

### Finding 1: astAddRegion dereferences a NULL FrameSet for a SkyFrame whose System is Unknown

The corpus document `geo-c` is the single line

```
Circle GEO_C 10 20 1
```

which an StcsChan with `StcsArea` set reads, with a warning, to a Circle on a SkyFrame whose `System` is `Unknown`.
Adding it to a Moc with `astAddRegion` crashes the process with a segmentation fault in `astGetMapping_`, called from `AddRegion`.
It crashes at the PR head `380ff80f` and at the pin `82aabf65`, so it predates PR 124.

In `moc.c`, `AddRegion` calls `astConvert( picked_frame, fs, "" )` (near line 2802) to get the FrameSet from the Region's Frame to the HPX12 grid.
There is no conversion from a SkyFrame of unknown system, so `astConvert` returns NULL without setting the status, and the next line passes that NULL to `astGetMapping` without checking it.
`AddPixelMask<X>` has the same pattern near line 2303, where the result of `astConvert( picked, fs, "" )` goes to `astGetMapping` unchecked.

A reproducer, with `source` delivering the text above line by line as `ast_tester/check_stcs_corpus.c` does:

```c
AstStcsChan *ch = astStcsChan( source, NULL, "StcsArea=1" );
AstRegion *region = astRead( ch );
AstMoc *moc = astMoc( " " );
astSetI( moc, "MaxOrder", 8 );
astAddRegion( moc, AST__OR, region );   /* segmentation fault */
```

The expected behavior is an error status, as a Region without a pair of celestial axes gets (`AST__NOSKY`, "The supplied Box does not contain a pair of celestial coordinate axes."), so that the caller can clear it and go on.
`tools/oracle_fixtures/stcs_moc_probe.c` builds each document's Mocs in a child process, and records this crash in `NO_MOC` as `("geo-c", -11, "signal 11 (Segmentation fault) in astAddRegion at MaxOrder 8")`, so the row changes when C is fixed.

## Oracle corrections

### The Ellipse predicate

The corpus document `ellipse` is the single line

```
Ellipse ICRS 10 20 4 2 30
```

At MaxOrder 12 the C Moc held 122,628 cells and the center-rule band oracle 122,617.
The 11 cells only C held, at order 12 with their centers in degrees, were:

| cell | longitude | latitude |
|---|---|---|
| 80976524 | 9.931641 | 16.928517 |
| 80978250 | 9.371338 | 16.607110 |
| 80990116 | 11.140137 | 18.043145 |
| 81287964 | 7.426758 | 17.045528 |
| 81296893 | 7.218018 | 18.033337 |
| 81340941 | 7.218018 | 18.111813 |
| 81364605 | 7.305908 | 18.898535 |
| 81389060 | 7.932129 | 20.612801 |
| 81570980 | 9.030762 | 22.175287 |
| 81585895 | 10.700684 | 23.409383 |
| 81586058 | 10.777588 | 23.439872 |

The oracle held no cell that C did not, and at MaxOrder 8 and 10 the two agreed exactly.

The oracle modeled the Ellipse on the plane tangent to the sphere at its center (the orthographic projection), with the sines of the semi-axes as the projected semi-axes.
At each of the 11 centers its elliptical distance exceeded 1 by between 1.8e-6 and 1.7e-4.

AST defines the Ellipse otherwise.
`ellipse.c`'s `Transform` resolves the offset of each point from the center with `astResolvePoints`, which on a SkyFrame gives the signed geodesic distance along the great circle from the center through the end of the major axis and the geodesic distance across it.
A point is inside when `(px/a)² + (py/b)² <= 1`, with the semi-axes `a` and `b` as geodesic distances, the end of the major axis being the point at distance `a` from the center along the position angle.

A C program built against the PR head `380ff80f` read the document through an StcsChan and called `astPointInRegion` on the 11 centers.
All 11 are inside, and stay inside when each coordinate is moved by 5e-7 degrees either way; the center is inside and (10, 25.5) is outside.

The oracle's Ellipse is now AST's definition, implemented with its own vector arithmetic, and it agrees with C's Moc of `ellipse` at MaxOrder 8, 10 and 12.

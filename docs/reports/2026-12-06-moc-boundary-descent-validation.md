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

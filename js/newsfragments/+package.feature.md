This is the first release of the npm package `starlink-ast`, the library compiled to WebAssembly with a TypeScript layer, for browsers and Node 24 and newer.
It covers:

- FITS headers, read and written, with the FitsChan card methods, the warnings as a list, and `-TAB` tables from typed arrays;
- the Frame classes, with a constructor for each but the Regions, the simple Mappings and the FrameSet operations, including `findIdent`, `pickAxes` and `mapSplit`, and Native text;
- transforms of whole axes with `tran`, and of single points with `tranPoint` and `formatPoint`, with `NaN` for a bad value;
- every attribute of an object by its name, and an `AstError` with AST's code and message for every failure.

An object argument is copied, and an object is freed with `free()` or a `using` declaration.

# Changelog

All notable changes to the published crates of this repository, `starlink-ast` and, once it is published, `starlink-ast-capi`, and to its npm package are recorded here.
The entries of each release are grouped as the C library's release notes are, leaving out a group with no entries: changes that may break existing code, changes in behavior, new features, hardening against corrupt input, performance, serialization fixes, bug fixes, documentation, and build and test changes.
Each entry says what a user of the crate sees, compared with the last published version.
The crates follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) as Cargo applies it: while a version is `0.y.z`, a change that breaks the public API raises `y` and anything else raises `z`.
Each crate is versioned on its own, so a version heading names its crate, and an entry under `Unreleased` names its crate when the repository publishes more than one.
The npm package `starlink-ast`, built from `js/`, is versioned on its own too: its version headings and its entries under `Unreleased` name it `js`.

## [Unreleased]

### New features

- `js`: the npm package `starlink-ast`, the library compiled to WebAssembly with a TypeScript layer, for browsers and Node 24 and newer.
  It reads and writes FITS headers, with the FitsChan card API, warnings as a list and `-TAB` tables from typed arrays, and Native text; constructs the Frame classes and the simple Mappings; transforms points per axis with `NaN` for a bad value in both directions, through `tran`, `tranPoint` with an output array, and `formatPoint` for a pointer readout; offers the FrameSet operations, with `findIdent`, `pickAxes` and `mapSplit`; reaches every object's attributes by name; and throws an `AstError` with AST's code and messages.
  Every object argument is copied, and an object is freed with `free()` or a `using` declaration.
  `js/README.md` documents it, and its examples are type-checked with TypeScript 6.0 and the current release.
- `js`: `Plot`, a FrameSet that draws coordinate grids, borders, curves, markers and text through the graphics backend each drawing method is given: an `SvgGrf`, which draws an SVG document in WebAssembly, or any JavaScript object with the methods of the `Grf` interface, called once per method with the object as `this`.
  What a backend throws is thrown by the drawing method, which leaves the Plot usable.
  A FitsChan read or `fromNative` of a Plot returns one, and a Plot is accepted wherever a Frame or a Mapping is.
- `js`: `CanvasGrf`, a backend drawing on a canvas 2-D context, on a page or in a Worker, in pixels with y running up; it measures text with the context's fonts, and colours, fonts and markers are PGPLOT's unless lists are given.
  With `unitSquare`, graphics coordinates 0 to 1 span the canvas, as a projected `Scene` draws them.
- `js`: `Plot3D`, a FrameSet that draws the coordinate grid of a cube on its faces, with its border, text and markers, through any JavaScript object with the methods of the `Grf3D` interface; a FitsChan read or `fromNative` of a Plot3D returns one, and it is accepted wherever a Frame or a Mapping is.
- `js`: `Scene`, a 3-D backend that records what a Plot3D draws, to be projected onto any 2-D backend from any viewpoint without drawing the grid again; `Orbit`, `Camera` and `Window` choose the viewpoint, and `legibleScale` the scale at which its text is legible.

## [starlink-ast 0.2.0] - 2026-12-29

This release adds five classes: Plot and Plot3D, which draw annotated coordinate grids, and StcsChan, XmlChan and YamlChan, which read and write STC-S, XML and ASDF.
It follows version 9.7.0 of the C library, in which the reading and writing of FITS-WCS headers was compared with WCSLIB and the differences removed, and most of the changes and fixes below make the crate agree with that version.
PolyMap, ChebyMap and SplineMap, which describe the distortions of modern cameras, transform large numbers of points between 2 and 20 times faster.
Building the crate no longer needs a C compiler, and it can be compiled to WebAssembly for a browser.

### Changes that may break existing code

- These methods now use an enum, whose variants say what the value means, or a more suitable type.
  Attribute strings and dumps hold the same integers as before, and `From<i32>` makes each enum from the C library's integer.
  - `FitsChan::sip_replace` and `set_sip_replace` use `SipReplace`: `PolyFit` for `true`, `No` for `false`, and the new `Iterate`.
  - `FitsChan::poly_tan` and `set_poly_tan` use `PolyTan`: `Auto`, `No` and `Yes` for -1, 0 and 1.
  - `ChannelConfig::full` and `set_full` use `Full`: `Minimal`, `Standard` and `Maximum` for -1, 0 and 1.
  - `ChannelConfig::report_level` and `set_report_level` use `ReportLevel`: `None`, `Changes`, `Defaults` and `All` for 0 to 3.
  - `FitsChan::force_tab` and `set_force_tab` use a `bool` rather than an `i32`.
  - `SplineMap::inv_niter` and `set_inv_niter` use an `i32` rather than a `usize`, and a count of zero or less makes no iterations.
- These functions now return an `AstResult`:
  - `UnitMap::new`, `ShiftMap::new` and `CmpFrame::new`, which refuse more than `constants::MXAXES` (65536) coordinates or axes;
  - `FrameSet::variant`, `test_variant`, `clear_variant` and `all_variants`, which report Frames that mirror each other's variants in a loop, as in a corrupt dump, rather than never returning;
  - `TimeFrame::time_origin_cur`, since the conversion to the current Unit can fail;
  - `PolyMap::set_tol_inverse`, which refuses a value that is not positive and finite.
- `ChebyMap::forward_lbnd` and `forward_ubnd` return an `Option`, which is `None` for a ChebyMap that has no forward coefficients or was read from a dump without a bounding box.
- A PolyMap with no forward coefficients has no iterative inverse: `iter_inverse` is false for it by default, and `set_iter_inverse(true)` is an error.
- `AnyObject` is `#[non_exhaustive]`, so a `match` on it needs a wildcard arm, and later releases can add classes to it without breaking code.
- No Mapping, Frame or other object is `Sync` or `UnwindSafe`.
  The simpler Mappings and most of the Frames were in 0.1.0, although the user guide said that objects are not `Sync`.
  Move a clone of the object to each thread instead of sharing a reference to it.
- The `simd-eval` feature has been removed, with the module `mappings::polymap_simd` and the `PolyMap` methods `forward_simd_2d_into`, `inverse_simd_2d_into` and their `_nan` forms.
  The ordinary forward transformation of a PolyMap is now faster than they were.
- `frames::validate_permutation` has been removed; `Frame::perm_axes` checks the permutation it is given.
- Rust 1.89 or later is needed.

### Changes in behavior

- The `CUNITi` keywords of celestial axes are now used when a FITS header is read, so `CRVALi` and `CDELTi` can be in units such as arcseconds.
  A value that is not a unit of angle is treated as degrees, and reported by the new `BadUnit` condition of the Warnings attribute, which is on by default.
  Writing a FrameSet over a header with `CUNITi` cards on its celestial axes changes them to `deg`.
- A header with the AIPS GLS projection and a non-zero reference latitude is now read with the graticule upright, as AIPS defines it, and so is a FITS-CLASS header with no projection code.
  Positions were wrong by up to 11 arcseconds at two degrees from a reference position at a latitude of 5 degrees, and by tens of degrees in some all-sky images.
  A GLS header with `CDi_j`, `CDiiijjj`, `PCiiijjj` or `CmVALi` keywords is still read as SFL, which is what IRAF and the FITS-PC encoding mean by it.
- The projection parameters `PVi_1` and `PVi_2` of the longitude axis, which give the native coordinates of the fiducial point, are now used if `PVi_0` is zero or missing, as FITS-WCS paper II requires.
  They are ignored, with a `BadPV` warning, if they would put the image 90 degrees from its stated position, as zero values do for an azimuthal projection such as TAN.
  The default value of `LONPOLE` now includes `PVi_1`, as in version 4.0 of the FITS Standard; an image with a non-zero `PVi_1` and no `LONPOLE` was read as if rotated about its reference pixel.
- The `VELREF` keyword is now used when a header is read with the FITS-AIPS or FITS-AIPS++ encoding, for the standard of rest and to choose between radio and optical velocities.
  These encodings also now write `VELREF`, and use the CTYPE `VELO` for an axis that is linear in optical velocity.
  They used `VOPT`, which AIPS does not know.
- The polynomial that a `FitsChan` read fits to the inverse of a SIP distortion is now accurate to 0.01 pixels over the image and a margin of a tenth of its size.
  It could be wrong by a few hundredths of a pixel, or by many if the reference pixel was far outside the image.
  The inverse is found by iteration if no fit is good enough, or if the image is very small or its size is not known.
  `SipReplace::Iterate` (-1 in an attribute string) always uses iteration, which is accurate at any distance from the image.
- The projections of a WcsMap now give the results of version 8.10 of WCSLIB.
  Those of CSC were wrong by up to 3 arcseconds near the centers of the polar faces and by a few hundredths of an arcsecond elsewhere.
  There were also differences in small areas of the QSC, PCO, COP and MER projections, in HPX at the edges of facets or with unusual values of H and K, and in ZPN with a polynomial of degree 2.
- The scale of a non-linear spectral axis, such as one with a CTYPE of `VRAD-V2F` or `WAVE-GRI`, is now found from an exact derivative when a FITS header is read or written, which can change it by about one part in a million.
  `rate` also gives the exact derivative of a GrismMap or of the spectral axis of a SpecMap, which could be wrong by 4% for a radio or optical velocity of zero.
- A `FitsChan` no longer writes a FITS-WCS header that cannot describe the FrameSet.
  It now refuses an array with a pixel axis that has no effect on the world coordinates, unless the FitsChan shows that the axis has a single pixel, and a FrameSet in which the effect of moving along one pixel axis depends on the position on another.
- Precession no longer includes the frame bias between the ICRS and the mean equator and equinox of J2000.0, and now agrees with ERFA.
  This changes conversions between FK5 coordinates of different equinoxes, and between FK5 and ecliptic coordinates, by up to 23 milliarcseconds.
- The conversion from FK5 to FK4 applies the fictitious proper motion as ERFA does, which moves positions very close to a pole by up to 28 milliarcseconds at an epoch of 1980 and 0.3 arcseconds at 2050.
- A square ChebyMap with forward coefficients but no inverse coefficients now has an iterative inverse by default, including one read from an older dump.
  Positions that cannot be solved within the bounding box of the forward transformation are bad.
  `iter_inverse`, `niter_inverse` and `tol_inverse`, with their `set_`, `test_` and `clear_` forms, control it as they do for a PolyMap.
- An infinite coordinate, shift, scale, matrix element or constant is now a number, as in the C library, where it was taken to be bad.
  Only `BAD_VALUE` and NaN are bad, and an operation with no value, such as infinity less infinity, gives a bad result.
  `MatrixMap::new` and `LutMap::new` still take an infinite element to be bad.
  Use `BAD_VALUE`, not infinity, for an Interval that has no limit on an axis: one with an infinite limit contains no point.
  The geometry methods of a Frame, such as `distance` and `offset`, take only `BAD_VALUE` to be bad, and give NaN for a NaN.
- The results of SplineMap, SphMap, WcsMap, the inverse of a full MatrixMap and the conversions of a SlaMap to and from FK4 may differ from those of 0.1.0 in the last digits.
  Those of SplineMap, SphMap, WcsMap and SlaMap may also differ in them between processors with and without a fused multiply-add.
- The inverse of a SplineMap no longer depends on the other positions transformed in the same call.
  A position outside the area that the spline covers, which can be smaller than the range of its knots, is always bad.
- `Moc::add_region` now finds the cells of a Region by sampling its boundary.
  The Moc holds the cells whose centers are inside the Region whatever the value of MinOrder, which now affects only the time taken.
  A Moc may gain small or thin features that the old search missed, and may lose a few cells whose centers it did not test.
  A cell with its center exactly on the boundary is included if the Region is closed and left out if it is open, which was the opposite for some Regions.
- `regions::mask` now honors the Closed attribute when it masks the inside of a Region, so points on the boundary are masked if the Region is closed (the default) but not if it is open.
  The boundary of a closed Region was in neither the inside nor the outside mask.
- A `FitsChan` refuses to make a card that holds a character that is not printable ASCII, which FITS does not allow, whether it comes from a `set_fits_*` method or from an object being written.
  Such a card in a header that is read is kept as it is.
- An axis with a CDELT of zero in a FITS header is given a pixel size of a millionth of its CRVAL, or 1.0 if CRVAL is zero.
  It was 1.0 for any CRVAL.
- A DssMap gives bad values for a sky position 90 degrees or more from its plate center, rather than the pixel position of the point on the opposite side of the sky.
- MathMaps are equal if their functions compile to the same operations and constants, whatever the names of their variables, and so more of them cancel in `simplified`.
- `CmpMap::map_split` flattens nested series CmpMaps, and does not split a CmpMap that has an Ident.
  `remove_regions` replaces a component Mapping that is a Frame with a UnitMap, even a FrameSet that holds no Region.
- Many errors now have the C library's code and message.
  Among those with a new code are inverse coefficients given to `ChebyMap::new` without their bounding box (`Nobox`) and a Region added to a Moc whose coordinates cannot be converted to ICRS (`Nocnv`).
- `constants::PACKAGE_STRING`, which a Moc writes in its FITS header, is `ast 9.7.0`.

### New features

- `Plot` is a FrameSet that draws annotated coordinate grids, borders, curves, markers, text and the outlines of Regions, with the attributes of the C library's Plot.
  The drawing methods are those of the `plot::Draw` trait, and each is given the backend to draw with: `grf::SvgGrf`, which writes an SVG document, `grf::LogGrf`, which logs each call, or any type that implements the `grf::Grf` trait.
  - `grf::SvgOptions` sets the size and appearance of the SVG document, including PGPLOT's proportions, positions finer than a pixel and Unicode text.
  - A backend that reports `grf::GrfCap::Unicode` is given a true minus sign in the labels of a grid.
  - `Plot::used_values` gives the values a grid uses for the attributes that are not set.
- `Plot3D` draws the grid of a 3-dimensional coordinate system on the faces of a cube, through the `plot3d::Draw3d` trait and a `grf::Grf3d` backend.
  The backend `grf::SceneGrf3d` records what is drawn, and `grf::project_scene` draws the recording with any 2-dimensional backend, as seen by a `grf::Camera`, which `grf::Orbit` places by azimuth, elevation and distance.
- `StcsChan` reads and writes IVOA STC-S descriptions as Regions, or as KeyMaps of their coordinates and properties.
- `XmlChan` reads and writes any object as XML, and reads the V1.20 draft of the IVOA's STC-X as Frames and Stc Regions.
  A document in the namespace of the later V1.30 is refused.
- `YamlChan` reads the `wcs` object of an ASDF file as a FrameSet, writes a FrameSet, Frame or Mapping as ASDF, and reads and writes any object as YAML in its NATIVE encoding.
  Large documents made to exhaust memory or time are refused; the limits are the `MAX_YAML_*` constants in `constants`.
- The `attribute-strings` feature, off by default, adds the `attributes::Attributes` trait, which sets, gets, tests and clears attributes by name with the C library's syntax, as in `"System=FK5, Label(1)=RA"`.
  It does not yet cover the Regions, FluxFrame, SpecFluxFrame, or the Channels other than FitsChan.
- `CmpFrame` is now a `Mapping`, as in the C library: a component that is a Region or a FrameSet transforms its axes, and any other leaves them unchanged.
- The `classes` module gives the class of a `dyn Mapping` or `dyn Frame`, and `classes::class_is_a` and `AnyObject::is_a` test a class against an ancestor.
- Units may be written with the micro sign or Greek mu (`µm`, `μJy`) and with `Å`.
- The crate can be compiled for `wasm32-unknown-unknown`, and reads the clock of the browser there.
- New methods on existing types:
  - `Frame::gap`, `centre`, `abbrev`, `fields` and `minus_signs`, which choose the spacing of ticks and take formatted axis values apart;
  - `Frame::as_frameset` and `Mapping::as_frameset`, which give the FrameSet that an object is;
  - `SpecFrame::set_rest_freq_in`, which takes a frequency, wavelength or energy with its units;
  - `Moc::cell_boundary`, which gives points on the edge of a HEALPix cell;
  - `BoxRegionBuilder::from_dyn` and `from_dyn_bounds`, which make a Box in a boxed Frame;
  - `StcBuilder::obs`, which gives an StcObsDataLocation the position of its observatory;
  - `AnyObject::from_frame`, `ErrorCode::c_name` and `IntraTransform::transform_nan`.

### Hardening against corrupt input

- Reading a corrupt dump, or a FITS header in the Native encoding, could panic, never return, exhaust memory, or give an object that failed when it was used.
  Each class now makes the checks that the C library makes, and fails with its message.
  A value of the wrong type, such as `Nin = 1.5`, is an error rather than being truncated or replaced by a default, and so is an unknown name, such as that of a standard of rest.
- Input that is nested too deeply is refused rather than overflowing the stack.
  The limits are `constants::MAX_NATIVE_NESTING`, `MAX_EXPRESSION_NESTING` for a MathMap and `MAX_UNIT_NESTING` for a units string.
- The following no longer panic, run for ever or exhaust memory:
  - reading a FITS header with a huge `WCSAXES`, or with a few tens of WCS axes;
  - reading a dump with an item whose name is not ASCII;
  - reading or writing an object with many thousands of axes, or simplifying one;
  - formatting an axis value with a huge field width or precision;
  - reading a string MOC with a range of many cells;
  - using a Polygon whose vertices are extremely far apart, making a grid of points in a Box of no width, or masking with a Region that has no upper limit;
  - transforming with a SplineMap at some positions near the edge of its knots;
  - finding the `rate` of a Mapping at a position extremely close to zero, or using the `gauss` function of a MathMap with an infinite mean and no width.

### Performance

- Transforming large numbers of points is faster.
  For 100,000 points, the gains since 0.1.0 on an Apple M4 Max are:
  - cubic SplineMap: 9.5 times, and 20 times for its inverse;
  - ChebyMap: 8 times;
  - PolyMap: 2.4 times, and 4.7 times for its iterative inverse;
  - MatrixMap with a full matrix: 2.2 times;
  - TimeMap between TAI and UTC: 2.4 times, and 2 times for its inverse;
  - WcsMap: 1.35 to 1.7 times from the sphere to the plane of a TAN, SIN or ZPN projection, and up to 1.3 times in the other direction;
  - LutMap and SpecMap: 1.5 times;
  - SphMap: 1.1 times from Cartesian to spherical coordinates, and 1.25 times in the other direction.
- For complete images, the gains are:
  - a detector of LSSTCam, the camera of the Vera C. Rubin Observatory, with a SplineMap: 3.2 times to the sky, and 6.7 times to pixels;
  - a header with a SIP distortion: 1.3 times to the sky, and 2.3 times to pixels;
  - a header with a TNX or DSS polynomial: 1.4 to 1.7 times;
  - a spectral cube: 1.3 times to world coordinates, and 1.7 times to pixels.
- A single position is also transformed faster by many Mappings: 10 times by the inverse of a cubic SplineMap, 6 times by the iterative inverse of a PolyMap, and about twice by a PolyMap, ChebyMap, SplineMap or MathMap.
- On x86-64 processors, PolyMap, ChebyMap, SplineMap, SphMap, WcsMap and the conversions of a SlaMap to and from FK4 use AVX2 or AVX-512 instructions if the processor has them, with no build option.
- Some things are slower:
  - a NormMap takes about 1.2 times as long for many points;
  - a SphMap takes up to 1.5 times as long from Cartesian to spherical coordinates for ten points or fewer, and a WcsMap about 1.1 times for a single position in some projections.
- `Mapping::transform_into_nan` is now the method to use for data that never holds `BAD_VALUE`.
  No Mapping converts between NaN and `BAD_VALUE` in it any more, apart from an IntraMap whose function has no NaN path of its own, so it is no slower than `transform_into` in almost every case, and up to about 1.5 times faster.
- The Mapping that aligns two images with the same projection is now linear, and so exact and much faster, if only one of them has `LONPOLE` and `LATPOLE` keywords or a projection parameter with its default value.
- `regions::mask` no longer copies the whole data array when it masks the outside of a Region, or the inside of a negated one.
- Adding a large Region or pixel mask to a Moc whose MinOrder is not set no longer needs four times the memory for each further order.

### Serialization fixes

- Reading a FITS header:
  - positions were wrong, by tens of degrees in some cases, if `PVi_0` was not zero, and the pole was wrong if it was given by `PVi_3` and `PVi_4`, which were ignored;
  - every pixel in a row or column could be given the same position if the SIP distortion of an axis had no term in that axis;
  - celestial longitudes were wrong by 180 degrees if the fiducial point was at the native south pole and at a celestial pole, and positions were wrong by up to 2 arcseconds if it was very close to a native pole;
  - positions could be wrong or bad in a CAR projection if the reference pixel was more than 180 degrees from the center of a rotated image, or if there were no `NAXISi` cards and the first pixel was just over 180 degrees from the reference pixel;
  - a FITS-PC or FITS-IRAF header that also has the FITS-WCS form of a keyword is read from the FITS-PC form, and its matrix is used for every axis description;
  - a header that has no valid meaning is now refused, as in the C library: one with a matrix that cannot be inverted, a CROTA or CAR projection without the CDELT it needs, a `NAXISi` that is not a number, a keyword with an axis number above 99, or a grism with no solution at its reference wavelength.
- Writing a FITS-WCS header:
  - an array with fewer pixel axes than WCS axes, such as the image of a slit or a single spectrum, or with an axis that has a single pixel, could be given a header that was wrong or could not be read back, or none at all;
  - an axis described by a look-up table was usually wrong, or not written, if the pixel axes were in a different order from the WCS axes;
  - the standard of rest and rest frequency were left out for a nearly linear spectral axis that no FITS-WCS algorithm describes exactly;
  - a spectral axis in joules was not written, and one that covers a very small range could be given a CTYPE that does not exist;
  - LONPOLE could be wrong, or the image not be written, for the XPH, AZP, SZP and SIN projections with the reference point at a celestial pole, and for zenithal projections in which `PVi_0` is 1;
  - many TSC, CSC, QSC and HPX images that include pixels beyond the edge of the map were refused, as were some SFL images centered on a celestial pole;
  - CRPIX values were wrong if the matrix that relates pixel to world coordinates had very small elements;
  - unnecessary LONPOLE keywords are no longer written, the code GLS is written as SFL, and a grism that gives no wavelength is not written as a `-GRI` or `-GRA` axis;
  - a FrameSet with two spectral axes, two different sky coordinate systems, or distorted celestial axes that share pixel axes with others is refused, and a SkyFrame with a Domain other than SKY is written as two ordinary axes;
  - a DATE-OBS is no longer written for an MJD-OBS that has no calendar date;
  - the description of the absolute coordinates of an offset sky system could be mixed with that of another Frame;
  - cards in the FitsChan that have no value for a coordinate keyword no longer cause an error, and a write that fails puts back the cards it had changed.
- Writing a header with a SIP distortion:
  - the reference pixel moved by about 0.01 pixels when a header was read and written again, or by several pixels if the distortion had constant terms;
  - the `A` and `B` polynomials no longer have constant or linear terms, which the SIP convention does not allow;
  - `A_ORDER` and `B_ORDER` are both always written, with values of at least 2, as other software needs;
  - a distortion with no linear terms, or extremely large ones, can be written, and the inverse polynomial is included whenever it can be fitted to within 0.01 pixels everywhere in the image;
  - the distortion of an alternate axis description is written, as well as that of the primary one.
- The older encodings:
  - an image with the AIPS GLS projection can be written with the FITS-AIPS or FITS-CLASS encoding whatever its reference position;
  - an image in which projection parameters move the reference position is no longer written with an encoding that cannot describe it, which gave positions that could be wrong by several degrees, nor is a FrameSet with more WCS axes than pixel axes;
  - the source velocity found from a FITS-CLASS header was wrong if the reference channel was not at the rest frequency;
  - a FITS-CLASS header is read correctly if frequency is its only axis, or if it has a STOKES axis among the others, and its velocity keywords are removed from the FitsChan by the read;
  - a spectrum with an undefined reference velocity is refused by the FITS-CLASS encoding, where a bad value was written to the header;
  - a FITS-WCS header for a spectrum in the rest frame of a source records the standard of rest of the source if SourceVRF is set but SourceVel is not;
  - all the plate keywords of a DSS header are removed from the FitsChan by the read.
- Native dumps:
  - an object keeps the KeyMap of associated data that its dump gives it, which was read and lost;
  - a PolyMap read from a dump with every attribute in it (`Full::Maximum`) no longer has IterInverse set;
  - simplified Mappings, Mappings with no inputs and PermMaps with unconnected axes are written as the C library writes them.
- `FileSource` reads the whole of a file that is not valid UTF-8, with U+FFFD in place of each invalid sequence.
  It stopped at the first line that had one, such as a Latin-1 character in a comment.
- A string MOC is written with spaces between its cells, as the MOC recommendation requires, rather than commas, which can still be read.
- `FitsChan::get_fits_i`, `get_fits_k` and `get_fits_ci` refuse a floating-point value that the integer type cannot hold, where they gave the nearest that it can.
- Writing an object that is not a FrameSet to a FitsChan, other than in the Native encoding, writes nothing and returns 0 rather than an error.

### Bug fixes

- `simplified` and `equal` treated terms smaller than 1e-12 in a WinMap, ShiftMap, ZoomMap or MatrixMap as zero, or as equal to each other.
  Such terms are usual for an axis in SI units, such as a wavelength in meters or an energy in joules, and the result could be a Mapping that was wrong.
- Whether a matrix can be inverted no longer depends on the units of its axes.
  One with a determinant below about 1e-20 was taken to be singular, which affected cubes with rotated sky axes and wavelength in meters, the iterative inverses of PolyMap and SplineMap, the conservation of flux by `resample` and `rebin_seq` in three or more dimensions, and `quad_approx` for a small region.
  A singular matrix that rounding errors had made look invertible is now recognized.
- A sky position could be given the wrong pixel coordinates, by thousands of pixels and with no error, in an image that has a TPV or TNX distortion and is far from its reference point, as the outer detectors of a wide-field camera are.
  The coordinates could also be bad in the row and column of the reference pixel.
- A rotation of less than about 3 milliarcseconds is no longer lost, so two images whose reference points are closer than that are aligned correctly.
- `simplified` gave a Mapping that was not equivalent to the original in these cases:
  - a GrismMap next to the inverse of a grism of a different order;
  - a PermMap that uses one constant for two axes, next to a ShiftMap, ZoomMap or WinMap that changes them by different amounts;
  - a PermMap with constant outputs, or that copies an output to several inputs, next to Mappings in parallel;
  - an inverted MatrixMap with zeros on or off its diagonal, or one that discards an axis, next to another Mapping.
- `simplified` now cancels a WcsMap or MatrixMap with its inverse whenever they are equivalent, and replaces a rotation between two SphMaps with a shift in longitude whenever their PolarLong values allow it.
- In the XPH (polar HEALPix) projection, positions near the center, the south pole and a native longitude of 180 degrees could be wrong or NaN.
  An XphMap transforms positions on the edges of its cells, and gives bad values for all those outside its grid.
- A copy of a CmpFrame inside another CmpFrame or a FrameSet lost its Digits, UseDefs and Mapping attributes, and the record of which of its System attributes are set.
- `transform_into_nan` gives the same bad points and the same errors as `transform_into` in every class.
  A SphMap gave a longitude for a point whose third coordinate was bad, and several classes accepted arrays of the wrong shape.
- These no longer give a NaN or another wrong value where the result is bad: a WcsMap or a 3-dimensional SpecMap given a NaN, a SelectorMap whose `badval` is NaN, a Region given a NaN for an axis it does not test, and the iterative inverse of a PolyMap given a point with one bad coordinate.
- A WcsMap with unusable projection parameters reports the error from every transform, rather than from the first alone.
- A ChebyMap no longer gives bad values for positions on the bounds of its own bounding box.
- `poly_tran` can fit a ChebyMap whose bounds were given in descending order.
- `rebin_seq` gives the bad value for output pixels that receive no data when only one output pixel receives any.
  It also applied `wlim` slightly too leniently if an odd number of output pixels received data.
- `Mapping::quad_approx` gives an accurate fit to a region that is far from the origin compared with its size.
- Regions:
  - a sky position could be on the wrong side of a Polygon if the line to it from a point inside passed through a vertex;
  - a point on the boundary of a component of a negated CmpRegion could be on the wrong side, and one that combines unbounded Regions with AND is no longer reported as bounded;
  - the overlap of a Prism with a negated Region was wrong;
  - a Polygon can have all its vertices at one position, and one with an undefined vertex is refused when it is made;
  - an Ellipse can be given the center it already has, which was an error when it was the uncertainty of another Region.
- Mocs:
  - a position at a pole, or on a meridian between two polar HEALPix facets, was reported outside a Moc that contains it;
  - a Region that covers more than half the sky could lose most of its cells;
  - a Moc with a MaxOrder of zero accepts a Region or a pixel mask.
- Frames:
  - `Frame::cast` found nothing for a cast into an object's own class, and for some into a parent class;
  - a source position given to `SpecFrame::set_ref_pos` is kept as it is, and a Unit is stored without trailing spaces;
  - a Frame may have no axes, so a conversion that gives one of the components of a CmpFrame none no longer fails;
  - two SpecFluxFrames convert only if both of their components do;
  - `system_string` is `Unknown` for a SkyFrame of unknown System, rather than `UNKNOWN`.
- A units string that cannot be parsed, such as `m*()`, is an error (`ErrorCode::Badun`) wherever units are converted, and one that divides by zero or takes the logarithm of a negative constant is reported as such.
- Dates and formats:
  - a year of two digits is in the range 1950 to 2049, rather than the first century;
  - a date whose day is outside its month, such as `2012-02-30`, counts on from the start of the month, where that one was read as 3 February;
  - a time with no calendar date is formatted as `<bad>`;
  - the Format conversions `%a` and `%c` and the `'` flag are accepted.

### Documentation

- The user guide has a new chapter on Plots, and new sections on reading and writing STC-S, XML, STC-X and ASDF.
- Five example programs, `stcschan_demo1` to `stcschan_demo5`, show how to use a StcsChan, including how to draw a description over a coordinate grid.
- [A report](https://github.com/Starlink/starlink-ast-rs/blob/main/docs/reports/2026-12-29-performance-rust-c-javascript.md) compares the speed of this release with that of version 9.7.0 of the C library.

### Build and test changes

- The routines of PAL, ERFA and WCSLIB that the crate uses are now Rust, so building it needs no C compiler.
  ERFA is version 2.0.1, which gives the same results as before.

## [starlink-ast 0.1.0] - 2026-10-26

### New features

- `starlink-ast`, a pure-Rust port of the Starlink AST library: the Mapping, Frame, FrameSet and Region classes, FitsChan for reading and writing FITS-WCS headers, the Native and MOC channels, KeyMap, Table and FitsTable, and a user guide ported from [SUN/211](https://starlink.eao.hawaii.edu/devdocs/sun211.htx/sun211.html), with transforms, simplification and serialization checked against the C library.

[Unreleased]: https://github.com/Starlink/starlink-ast-rs/compare/starlink-ast-v0.2.0...main
[starlink-ast 0.2.0]: https://github.com/Starlink/starlink-ast-rs/releases/tag/starlink-ast-v0.2.0
[starlink-ast 0.1.0]: https://github.com/Starlink/starlink-ast-rs/releases/tag/starlink-ast-v0.1.0

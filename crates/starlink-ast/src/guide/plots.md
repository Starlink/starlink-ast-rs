# Producing Graphical Output (Plots)

Graphical output from AST is performed through an Object called a [`Plot`](crate::plot::Plot), which is a specialized form of FrameSet.
A Plot does not represent the graphical content itself, but is a route through which plotting operations, such as drawing lines and curves, are conveyed on to a plotting surface to appear as visible graphics.

## The Plot Model

When a Plot is created, it is initialized by providing a FrameSet whose base Frame (as specified by its Base attribute) is mapped linearly or logarithmically (as specified by the [`log_plot`](crate::plot::Plot::log_plot) attributes) on to a *plotting area*.
This is a rectangular region in the graphical coordinate space of the underlying graphics system and becomes the new base Frame of the Plot.
In effect, the Plot becomes attached to the plotting surface, in rather the same way that a basic FrameSet might be attached to (say) an image.

The current Frame of the Plot (derived from the current Frame of the FrameSet supplied) is used to represent a *physical coordinate system*.
This is the system in which plotting operations are performed by your program.
Every plotting operation is then transformed through the Mapping which inter-relates the Plot's current and base Frames in order to appear on the plotting surface.

An example may help here.
Suppose we start with a FrameSet whose base Frame describes the pixel coordinates of an image and whose current Frame describes a celestial (equatorial) coordinate system.
Let us assume that these two Frames are inter-related by a Mapping within the FrameSet which represents a particular sky projection.

When a Plot is created from this FrameSet, we specify how the pixel coordinates (the base Frame) map on to the plotting surface.
This simply corresponds to telling the Plot where we have previously plotted the image data.
If we now use the Plot to plot a line with latitude zero in our physical coordinate system, as given by the current Frame, this line would appear as a curve (the equator) on the plotting surface, correctly registered with the image.

A Plot is created with [`Plot::new`](crate::plot::Plot::new), which is given the FrameSet, the two opposite corners of the plotting area in graphics coordinates, and the coordinates those corners have in the FrameSet's base Frame:

```rust
use starlink_ast::plot::Plot;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;

// The image was displayed in the region of the plotting surface from
// (0.1, 0.1) to (0.9, 0.9) in graphics coordinates, and its pixel
// coordinates run from 0.5 to 200.5 on each axis.
let gbox = [0.1_f32, 0.1, 0.9, 0.9];
let pbox = [0.5, 0.5, 200.5, 200.5];
let plot = Plot::new(&wcsinfo, gbox, pbox)?;
# assert_eq!(plot.frameset().nframe(), 3);
# Ok::<(), starlink_ast::error::AstError>(())
```

There are a number of plotting methods provided, which all work in a similar way.
Plotting operations are transformed through the Mapping which the Plot represents before they appear on the plotting surface.
(Like any FrameSet, a Plot can be used as a Mapping.
In this case it is the inverse transformation which is used when plotting, *i.e.* that which transforms between the current and base Frames.)
It is possible to draw symbols, lines, axes, entire grids and more in this way.

The plotting methods are those of the [`Draw`](crate::plot::Draw) trait.
Each takes, as its first argument, the graphics backend through which the Plot is to draw: an implementation of the [`Grf`](crate::grf::Grf) trait ([Choosing a Graphics Package](#choosing-a-graphics-package)).
The examples in this chapter draw through a [`LogGrf`](crate::grf::LogGrf) whose output is discarded, so that they can be run anywhere.

## Plotting Symbols

The simplest form of plotting is to draw symbols (termed *markers*) at a set of points.
This is performed by [`draw_mark`](crate::plot::Draw::draw_mark), which is supplied with a set of physical coordinates at which to place the markers:

```rust
use starlink_ast::coords::PointSet;
use starlink_ast::plot::Draw;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::Plot;
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());

// The positions of the markers, in the Plot's physical coordinate system
// (here right ascension and declination, in radians).
let positions = PointSet::from_rows([
    [165.03_f64.to_radians(), -23.42_f64.to_radians()],
    [165.05_f64.to_radians(), -23.44_f64.to_radians()],
]);
let marker = 2;

plot.draw_mark(&mut grf, &positions, marker)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Here, the PointSet `positions` holds one point for each marker to plot, with one coordinate for each axis of the Plot's current Frame (remember, the physical coordinate space need not necessarily be 2-dimensional, even if the plotting surface is).
The integer `marker` specifies which type of marker to plot, using the numbering of the underlying graphics system.

## Plotting Geodesic Curves

There is no Plot method to draw a straight line, because any straight line in physical coordinates can potentially turn into a curve in graphical coordinates.
We therefore start by considering how to draw geodesic curves.
These are curves which trace the path of shortest distance between two points in physical coordinates and are the basic drawing element in a Plot.

In many instances, the geodesic will, in fact, be a straight line, but this depends on the Plot's current Frame.
If this represents a celestial coordinate system, for instance, it will be a great circle (corresponding with the behavior of the [`distance`](crate::frames::Frame::distance) method which defines the metric of the physical coordinate space).
The geodesic will, of course, be transformed into graphics coordinates before being plotted.
A geodesic curve is plotted using [`draw_curve`](crate::plot::Draw::draw_curve) as follows:

```rust
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
let start = [165.02_f64.to_radians(), -23.42_f64.to_radians()];
let finish = [165.06_f64.to_radians(), -23.45_f64.to_radians()];

plot.draw_curve(&mut grf, &start, &finish)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Here, `start` and `finish` are arrays containing the starting and finishing coordinates of the curve.
The [`offset`](crate::frames::Frame::offset) and [`distance`](crate::frames::Frame::distance) methods can often be useful for computing these ([Calculating Distances, Angles and Offsets](crate::guide::frames#calculating-distances-angles-and-offsets)).

If you need to draw a series of curves end-to-end (when drawing a contour line, for example), then a more efficient alternative is to use [`draw_poly_curve`](crate::plot::Draw::draw_poly_curve).
This has the same effect as a sequence of calls to `draw_curve`, but allows you to supply a whole set of points at one time.
`draw_poly_curve` then joins them, in sequence, using geodesic curves:

```rust
use starlink_ast::coords::PointSet;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
let coords = PointSet::from_rows([
    [165.02_f64.to_radians(), -23.42_f64.to_radians()],
    [165.03_f64.to_radians(), -23.43_f64.to_radians()],
    [165.05_f64.to_radians(), -23.44_f64.to_radians()],
    [165.06_f64.to_radians(), -23.45_f64.to_radians()],
]);

plot.draw_poly_curve(&mut grf, &coords)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Here, the PointSet `coords` supplies the coordinates of the points to be joined, in the Plot's physical coordinate system, one point per row.

## Plotting Curves Parallel to Axes

As there is no Plot method to draw a "straight line", drawing axes and grid lines to represent coordinate systems requires a slightly different approach.
The problem is that for some coordinate systems, these grid lines will not be geodesics, so `draw_curve` and `draw_poly_curve` ([Plotting Geodesic Curves](#plotting-geodesic-curves)) cannot easily be used (you would have to resort to approximating grid lines by many small elements).
Lines of constant celestial latitude provide an example of this, with the exception of the equator which is a geodesic.

The [`draw_grid_line`](crate::plot::Draw::draw_grid_line) method allows these curves to be drawn, as follows:

```rust
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
let axis = 1;
let start = [165.02_f64.to_radians(), -23.45_f64.to_radians()];
let length = 0.04_f64.to_radians();

plot.draw_grid_line(&mut grf, axis, &start, length)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Here, `axis` specifies which physical coordinate axis we wish to draw parallel to.
The `start` array contains the coordinates of the start of the curve and `length` specifies the distance to draw along the axis in physical coordinate space.

## Plotting Generalized Curves

We have seen how geodesic curves and grid lines can be drawn.
The Plot class includes another method, [`draw_gen_curve`](crate::plot::Draw::draw_gen_curve), which allows curves of *any* form to be drawn.
The caller supplies a Mapping which maps offset along the curve (normalized so that the start of the curve is at offset 0.0 and the end of the curve is at offset 1.0; offset need not be linearly related to distance) into the corresponding position in the current Frame of the Plot.
`draw_gen_curve` then takes care of Mapping these positions into graphics coordinates.
The choice of exactly which positions along the curve are to be used to define the curve is also made by `draw_gen_curve`, using an adaptive algorithm which concentrates points around areas where the curve is bending sharply or is discontinuous in graphics coordinates.

```rust
use starlink_ast::mappings::MathMap;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());

// A parabola in (right ascension, declination), as a function of the
// offset "t" along the curve from 0 to 1.
let curve = MathMap::new(
    1,
    2,
    &["ra = 2.8803 + 0.0007 * t", "dec = -0.4088 - 0.0004 * t * t"],
    &["t"],
)?;

plot.draw_gen_curve(&mut grf, &curve)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

The IntraMap class ([Creating Your Own Private Mappings](crate::guide::intramaps)) may be of particular use in this context since it allows you to code your own Mappings to do any transformation you choose.

## Clipping

Like many graphics systems, a Plot allows you to *clip* the graphics you produce.
This means that plotting is restricted to certain regions of the plotting surface so that anything drawn outside these regions will not appear.
All Plots automatically clip at the edges of the plotting area specified when the Plot is created.
This means that graphics are ultimately restricted to the rectangular region of plotting space to which you have attached the Plot.

In addition to this, you may also specify lower and upper limits on each axis at which clipping should occur.
This permits you to further restrict the plotting region.
Moreover, you may attach these clipping limits to *any* of the Frames in the Plot.
This allows you to place restrictions on where plotting will take place in either the physical coordinate system, the graphical coordinate system, or in any other coordinate system which is described by a Frame within the Plot.

For example, you could plot using equatorial coordinates and set up clipping limits in galactic coordinates.
In general, you could set up arbitrary clipping regions by adding a new Frame to a Plot (in which clipping will be performed) and inter-relating this to the other Frames in a suitable way.

Clipping limits are defined using the [`set_clip_region`](crate::plot::Draw::set_clip_region) method, as follows:

```rust
use starlink_ast::frames::FrameRef;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
let lbnd = [165.02_f64.to_radians(), -23.45_f64.to_radians()];
let ubnd = [165.06_f64.to_radians(), -23.42_f64.to_radians()];

plot.set_clip_region(FrameRef::Current, &lbnd, &ubnd)?;
# plot.draw_border(&mut grf)?;
# plot.clear_clip_region()?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Here, the [`FrameRef`](crate::frames::FrameRef) identifies the Frame within the Plot to which clipping is to be applied, while `lbnd` and `ubnd` give the limits on each axis of the selected Frame (so each has one element per axis of that Frame).

You can remove clipping with [`clear_clip_region`](crate::plot::Draw::clear_clip_region).

## Using a Plot as a Mapping

All Plots are also Mappings (just like the FrameSets from which they are derived), so can be used to transform coordinates.

Like FrameSets, the forward transformation of a Plot will convert coordinates between the base and current Frames (*i.e.* between graphical and physical coordinates).
This would be useful if you were (say) reading a cursor position in graphical coordinates and needed to convert this into physical coordinates for display.

Conversely, a Plot's inverse transformation converts between its current and base Frames (*i.e.* from physical coordinates to graphical coordinates).
This transformation is applied automatically whenever plotting operations are carried out by AST methods.
It may also be useful to apply it directly, however, if you wish to perform additional plotting operations (*e.g.* those provided by the native graphics system) at positions specified in physical coordinates.

```rust
use starlink_ast::mappings::Mapping;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::plot::Plot;
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;

// A cursor position in graphics coordinates, converted to physical
// coordinates by the forward transformation...
let (ra, dec) = plot.tran2(&[0.5], &[0.5], true)?;

// ...and back to graphics coordinates by the inverse transformation.
let (gx, gy) = plot.tran2(&ra, &dec, false)?;
# assert!((gx[0] - 0.5).abs() < 1e-6 && (gy[0] - 0.5).abs() < 1e-6);
# Ok::<(), starlink_ast::error::AstError>(())
```

There is, however, one important difference between using a FrameSet and a Plot to transform coordinates, and this is that clipping may be applied by a Plot (if it has been enabled using `set_clip_region`, [Clipping](#clipping)).
Any point which lies within the clipped region of a Plot will, when transformed, yield coordinates with the value [`BAD_VALUE`](crate::constants::BAD_VALUE).
If you wish to avoid this clipping, you should extract the relevant Mapping from the Plot (using [`mapping`](crate::frames::FrameSet::mapping) on the FrameSet the Plot is, [Extracting a Mapping from a FrameSet](crate::guide::framesets#extracting-a-mapping-from-a-frameset)) and use this, instead of the Plot, to transform the coordinates.

## Using a Plot as a Frame

Every Plot is also a Frame, so can be used to obtain the values of Frame attributes such as a Title, axis Labels, axis Units, *etc.*, which are typically used when displaying data and/or coordinates.
These attributes are, as for any FrameSet, derived from the current Frame of the Plot ([Using a FrameSet as a Frame](crate::guide::framesets#using-a-frameset-as-a-frame)).
They are also used automatically when using the Plot to plot coordinate axes and coordinate grids (*e.g.* for labelling them, [Plotting a Grid](#plotting-a-grid)).

Because the current Frame of a Plot represents physical coordinates, any Frame operation applied to the Plot will effectively be working in this coordinate system.
For example, the [`distance`](crate::frames::Frame::distance) and [`offset`](crate::frames::Frame::offset) methods will compute distances and offsets in physical coordinate space, while [`format`](crate::frames::Frame::format) and [`norm`](crate::frames::Frame::norm) will format physical coordinates in an appropriate way for display.

```rust
use starlink_ast::frames::Frame;
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::plot::Plot;
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
let label = plot.label(1)?;
let text = plot.format(1, 165.04_f64.to_radians())?;
# assert_eq!(label, "Right ascension");
# assert_eq!(text, "11:00:09.6");
# Ok::<(), starlink_ast::error::AstError>(())
```

## Regions of Valid Physical Coordinates

When points in physical coordinate space are transformed by a Plot into graphics coordinates for plotting, they may not always yield valid coordinates, irrespective of any clipping being applied ([Clipping](#clipping)).
To indicate this, the resulting coordinate values will be set to the value [`BAD_VALUE`](crate::constants::BAD_VALUE) ([Handling Missing (Bad) Coordinate Values](crate::guide::mappings#handling-missing-bad-coordinate-values)).

There are a number of reasons why this may occur, but typically it will be because physical coordinates only map on to a subset of the graphics coordinate space.
This situation is commonly encountered with all-sky projections where, typically, the celestial sphere appears, when plotted, as a distorted shape (*e.g.* an ellipse) which does not entirely fill the graphics space.
In some cases, there may even be multiple regions of valid and invalid physical coordinates.

When plotting is performed *via* a Plot, graphical output will only appear in the regions of valid physical coordinates.
Nothing will appear where invalid coordinates occur.
Such output is effectively clipped.
If you wish to plot in these areas, you must change coordinate system and use, say, graphical coordinates to address the plotting surface directly.

## Plotting Borders

The [`draw_border`](crate::plot::Draw::draw_border) method is provided to draw a (line) border around your graphical output.
With most graphics systems, this would simply be a rectangular box around the plotting area.
With a Plot, however, this boundary follows the edge of each region containing valid, unclipped physical coordinates ([Regions of Valid Physical Coordinates](#regions-of-valid-physical-coordinates)).

This means, for example, that if you were plotting an all-sky projection, this boundary would outline the perimeter of the celestial sphere when projected on to your plotting surface.
Of course, if there is no clipping and all physical coordinates are valid, then you will get the traditional rectangular box.
`draw_border` requires only the graphics backend:

```rust
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
let holes = plot.draw_border(&mut grf)?;
# assert!(!holes);
# Ok::<(), starlink_ast::error::AstError>(())
```

It returns a boolean value to indicate if any invalid or clipped physical coordinates were found within the plotting area.
If they were, it will draw around the valid unclipped regions and return `true`.
Otherwise, it will draw a simple rectangular border and return `false`.

## Plotting Text

Using a Plot to draw text involves supplying a string of text to be displayed and a position in physical coordinates where the text is to appear.
The position is transformed into graphical coordinates to determine where the text should appear on the plotting surface.
You must also provide a 2-element "up" vector which gives the upward direction of the text in graphical coordinates.
This allows text to be drawn at any angle.

Plotting is performed by [`draw_text`](crate::plot::Draw::draw_text), for example:

```rust
use starlink_ast::grf::{HJust, Justification, VJust};
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
let text = "NGC 1234";
let pos = [165.04_f64.to_radians(), -23.43_f64.to_radians()];
let up = [0.0, 1.0];
let just = Justification::new(VJust::Top, HJust::Left);

plot.draw_text(&mut grf, text, &pos, up, just)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Here, `text` contains the string to be drawn, `pos` is an array of physical coordinates and `up` specifies the upward vector.
In this case, the text will be drawn horizontally.
The final argument specifies the text justification, here indicating that the top left corner of the text should appear at the position given.

Further control over the appearance of the text is possible by setting values for various Plot attributes, for example [`Colour`](crate::plot::Plot::colour), [`Font`](crate::plot::Plot::font) and [`Size`](crate::plot::Plot::size).
Sub-strings within the displayed text can be given different appearances, or turned into super-scripts or sub-scripts, by the inclusion of escape sequences ([Controlling the Appearance of Sub-strings](#controlling-the-appearance-of-sub-strings)) within the supplied text string.

## Plotting a Grid

The most comprehensive plotting method available is [`draw_grid`](crate::plot::Draw::draw_grid), which can be used to draw labelled coordinate axes and, optionally, to overlay coordinate grids on the plotting area (the figure below).
The method is straightforward to use, simply requiring the graphics backend:

```rust
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
plot.draw_grid(&mut grf)?;
# Ok::<(), starlink_ast::error::AstError>(())
```

![A labelled coordinate grid for an all-sky zenithal equal area projection in ecliptic coordinates. This was composed and drawn via a Plot using a single method call.](figures/gridplot.svg)

It will draw both linear and curvilinear axes and grids, as required by the particular Plot.
The appearance of the output can be modified in a wide variety of ways by setting various Plot attributes.
The Label attributes of the current Frame are displayed as the axis labels in the grid, and the Title attribute as the plot title.
Sub-strings within these strings can be given different appearances, or turned into super-scripts or sub-scripts, by the inclusion of escape sequences ([Controlling the Appearance of Sub-strings](#controlling-the-appearance-of-sub-strings)) within the Label attributes.

## Controlling the Appearance of Sub-strings

Normally, each string of characters displayed using a Plot will be plotted so that all characters in the string have the same font size, color, *etc.*, specified by the appropriate attributes of the Plot.
However, it is possible to include *escape sequences* within the text to modify the appearance of sub-strings.
Escape sequences can be used to change color, font, size, width, to introduce extra horizontal space between characters, and to change the base line of characters (thus allowing super-scripts and sub-scripts to be created).
See the [`escape`](crate::plot::Plot::escape) attribute for details.

As an example, if the character string `10%^50+%s70+0.5+` is plotted, it will be displayed as "10<sup>0.5</sup>", that is, with a super-scripted exponent.
The exponent text will be 70% of the size of normal text (as determined by the Size attribute), and its baseline will be raised by 50% of the height of a normal character.

Such escape sequences can be used in the strings assigned to textual attributes of the Plot (such as the axis Labels), and may also be included in strings plotted using `draw_text`.

The Format attribute for the SkyAxis class includes the "g" option which will cause escape sequences to be included when formatting celestial positions so that super-script characters are used as delimiters for the various fields (a super-script "h" for hours, "m" for minutes, *etc.*).

The Plot interprets the escape sequences itself, drawing each piece of the string between them in turn, unless the graphics backend reports through [`Grf::cap`](crate::grf::Grf::cap) that it interprets them, in which case the whole string is passed to the backend.

## Producing Logarithmic Axes

In certain situations you may wish for one or both of the plotted axes to be displayed logarithmically rather than linearly.
For instance, you may wish to do this when using a Plot to represent a spectrum of, say, flux against frequency.
In this case, you can cause the frequency axis to be drawn logarithmically simply by setting the boolean [`log_plot`](crate::plot::Plot::log_plot) attribute for the frequency axis to `true`.
This causes several things to happen:

1. The Mapping between the base Frame of the Plot (which represents the underlying graphics world coordinate system) and the base Frame of the FrameSet supplied when the Plot was created, is modified.
   By default, this mapping is linear on both axes, but setting LogPlot for an axis causes the Mapping to be modified so that it is logarithmic on the specified axis.
   This is only possible if the displayed section of the axis does not include the value zero (otherwise the attempt to set a new value for LogPlot is ignored, and it retains its default value of `false`).
2. The major tick marks drawn as part of the annotated coordinate grid are spaced logarithmically rather than linearly.
   That is, major axis values are chosen so that there is a constant ratio between adjacent tick mark values.
   This ratio is constrained to be a power of ten.
   The minor tick marks are drawn at linearly distributed points between the adjoining major tick values.
   Thus if a pair of adjacent major tick values are drawn at axis values 10.0 and 100.0, minor ticks will be placed at 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0 and 90.0 (note only 8 minor tick marks are drawn).
3. If possible, numerical axis labels are shown as powers of ten, using super-scripts ([Controlling the Appearance of Sub-strings](#controlling-the-appearance-of-sub-strings)).

```rust
# use starlink_ast::FitsChan;
# use starlink_ast::channel::Channel;
# use starlink_ast::frames::FrameSet;
# use starlink_ast::grf::LogGrf;
# use starlink_ast::plot::{Draw, Plot};
# let header: String = [
#     "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
#     "CRPIX1  = 100.5", "CRPIX2  = 98.4",
#     "CRVAL1  = 165.04167", "CRVAL2  = -23.433889",
#     "CD1_1   = -0.0003333333", "CD2_2   = 0.0003333333",
# ].iter().map(|c| format!("{c:80}")).collect();
# let mut fitschan = FitsChan::new()?;
# fitschan.put_cards(&header)?;
# let wcsinfo = FrameSet::try_from(fitschan.read()?.unwrap())?;
# let mut plot = Plot::new(&wcsinfo, [0.1, 0.1, 0.9, 0.9], [0.5, 0.5, 200.5, 200.5])?;
# let mut grf = LogGrf::new(std::io::sink());
// Draw the first axis logarithmically.
plot.set_log_plot(1, true)?;
# assert!(plot.log_plot(1)?);
# Ok::<(), starlink_ast::error::AstError>(())
```

Whilst the LogPlot attribute can be used to control all three of the above facilities, it is possible to control them individually as well.
The [`log_ticks`](crate::plot::Plot::log_ticks) and [`log_label`](crate::plot::Plot::log_label) attributes control the behavior specified in items 2 and 3 above, but the default values for these attributes depend on the setting of the LogPlot attribute.
This means that setting LogPlot to `true` will switch all three facilities on, so long as `false` has not been assigned explicitly to LogTicks or LogLabel.

## Choosing a Graphics Package

The Plot class itself does not include any code for actually drawing on a graphics device.
Instead, it requires a set of functions to be provided which it uses to draw the required graphics.
These include functions to draw a straight line, draw a text string, *etc.*
You may choose to provide functions from your favorite graphics package, or you can even write your own!
To accommodate variations in the calling interfaces of different graphics packages, AST defines a standard interface for these routines: the [`Grf`](crate::grf::Grf) trait.
If this interface differs from the interface provided by your graphics package (which in general it will), then you must write a *wrapper type*, which implements the methods `Grf` expects but which then calls functions from your graphics package to provide the required functionality.

The backend is passed to each plotting method as its first argument, rather than being linked with the application or registered with the Plot.
An application can therefore switch between graphics systems simply by passing a different backend, and the same Plot can be drawn through several in turn.

Two backends come with the library:

- [`LogGrf`](crate::grf::LogGrf) draws nothing and writes a line of text for each call, which is useful for testing and for seeing what a Plot asks of a backend.
- [`SvgGrf`](crate::grf::SvgGrf) draws to SVG.

A third, for programs whose interface is built with [egui](https://docs.rs/egui), is in a crate of its own, [`starlink-ast-egui`](https://docs.rs/starlink-ast-egui).

Any of them can be used as a template for writing your own.
For details of the interface a wrapper type must provide, see the documentation of the [`Grf`](crate::grf::Grf) trait.

Three-dimensional graphical output, including fully annotated 3-D coordinate grids, is provided by the [`Plot3D`](crate::plot3d::Plot3D) class, which draws through the 3-D counterpart of this interface, [`Grf3d`](crate::grf::Grf3d), using the methods of the [`Draw3d`](crate::plot3d::Draw3d) trait.

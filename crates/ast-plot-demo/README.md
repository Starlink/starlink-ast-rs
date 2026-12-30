# ast-plot-demo

A window that draws the coordinate grid of a Starlink AST Plot through [egui](https://github.com/emilk/egui), with the backend of the [`starlink-ast-egui`](../starlink-ast-egui/README.md) crate.

Pick one of the grid test cases from the "Case" menu.
Each is a FITS header, a plot box and some Plot attributes, the same cases `starlink-ast`'s grid tests draw.
Edit the attributes in the field beside it, in the C library's `astSet` syntax (`Grid=1,Labelling=interior,Colour(axes)=3`), and press Enter to redraw; "Reset" restores the case's own attributes.
The grid is redrawn to fill the window when it is resized, and follows the light or dark theme.
Over the picture, the mouse wheel zooms about the pointer, 1.1-fold per 50 points, from 1 to 50 times; dragging pans, no further than the picture's edge; a double-click shows the whole picture again.
The view keeps through attribute changes and resets when another case is chosen.
The grid's labels move with the picture rather than being laid out again, so zoomed in they drift off the window with the grid's edges.
While the factor is not 1 a status line under the picture names it, `zoom 4.0×`.

```shell
cargo run -p ast-plot-demo --release
```

To draw a FITS header of your own, name it on the command line, with optional Plot attributes, FitsChan attributes and plot box, in the order the C library's `testgrid` takes them:

```shell
cargo run -p ast-plot-demo --release -- my.head "Grid=1,tickall=0" "carlin=1" 10 -10 300 280
```

The header opens first in the "Case" menu, with its attributes still editable, and the built-in cases follow it.
Without a plot box, the header's pixel grid is used, from `NAXIS1` and `NAXIS2`, each 100 if absent.
The only FitsChan attribute understood is `carlin=1`.
`--help` prints the usage.

## 3-D cases

The "Case" menu also lists 3-D cases under a "3-D" heading: the grid-only rows of the C library's Plot3D test (with their `mm` scale) and a unit cube from a 3-D FITS header, 20 in all.
Pick one as any other case; the attribute field and "Reset" work on it too.
The grid is drawn through a camera looking at the center of the box with +z up.
Drag with the mouse to turn it (0.5 degrees per pixel; dragging down raises the eye), and use the wheel to zoom.
"Reset view" returns to the automatic camera, and "Perspective" switches between a perspective and an orthographic view.
"Flat text", on by default, draws every label facing the screen at the size it would have facing the camera at its depth, so a title on a face seen edge on stays readable and fits the gap the grid left for it; switched off, text lies in its face's plane as in the C library's reference SVGs.
A case with no `mm` scale is recorded at `starlink_ast::grf::legible_scale` of its automatic window, at which a character is a fiftieth of the window high, so text facing the viewer is drawn at egui's normal font size, rather than at the C library's 200 mm per world unit; the rows with an `mm` scale keep it.
The 2-D cases are unchanged.
The demo cannot be run without a desktop, so the by-eye check of the 3-D mode is made by hand.

## STC-S regions and MOCs

The "Case" menu also has an "STC-S" heading that lists the documents of the STC-S test corpus that read to a Region on the sky, 25 today.
`geo-c` reads to a Region whose SkyFrame has an unknown system (an Earth frame) and is left out.
Documents with no space sub-phrase (pure time, spectral or redshift intervals) are not sky regions and are left out.
The grid is drawn on a synthesized ICRS sky centered on the barycenter of the region's boundary mesh, its extent twice the mesh's largest distance from that center: TAN below 30 degrees of extent, ZEA below 150, and AIT otherwise, for a region covering the whole sky, and for one whose mesh has no center (a hemisphere).
The region's outline is drawn through the Plot, and a `position` document (a PointList) is drawn as a marker.
The right side panel shows the document's STC-S text and the reader's warnings.

The wheel, drag and double-click gestures of the 2-D cases work here too, and the view keeps through order, layer and attribute changes.
When the factor is not 1 the status line ends with it, `zoom 4.0×`, and with the MOC off the line shows the factor alone.

The controls are:

- "MOC", off at start, draws AST's Moc of the region, cell by cell.
- "Order" (3 to 12) sets the HEALPix order; the Moc is rebuilt when the slider is released, not while dragging.
- "MinOrder = MaxOrder", on by default, makes AST's search start at the requested order and test every cell of the bounding box at its center; off, AST's default MinOrder (MaxOrder minus 5) applies and the search descends only along the region's boundary.
  Both give the same cells, since AST's search finds the cells whose centers are inside the region whatever MinOrder is; the switch changes only the time the Moc takes to build.
  Either way the normalized Moc merges four full sibling cells into their parent, which is drawn with its edges subdivided.
- "CDS bracket" overlays the corpus's two reference MOCs for the document, the cells wholly inside the region and the cells the region touches.
  It is enabled only when the corpus has a `.moc` and a `.fullin.moc` for the document and the order equals their order, 8 today; otherwise it is disabled with a tooltip saying why.
- "Copy MOC" and "Copy JSON" put the string and the JSON serializations of the AST Moc on the clipboard; they are enabled only while "MOC" is on.

AST's cells are filled translucent green (PGPLOT color 3) with a thin outline.
The CDS full-in cells are filled translucent magenta, and the cells the region touches without containing (the overlap set minus the full-in set) are outlined in magenta without a fill.
A full-in cell that AST's Moc lacks gets a heavier magenta outline, and an AST cell outside the overlap set a heavier green one.
A cell whose polygon cannot be filled (a coordinate the projection refuses, a cell reaching off the plot, or one straddling the projection's seam so that two consecutive points of its boundary are more than half the plot apart) is outlined through the Plot instead.

The status line reads like `Order 8: 1525 cells, 1500 filled, 25 not filled; CDS bracket: 12 below full-in, 40 above overlap; add_region 0.022 s`.
The `CDS bracket` clause is present when the CDS bracket is drawn.
The `zoom` clause is present when the picture is zoomed.
When the Moc is empty a reason follows: `0 cells: the point contains no cell center` for a point, `0 cells: the C library's Moc of a Region covering the whole sky is empty (Starlink/ast issue 116)` for the whole sky, and otherwise `0 cells: no cell center lies inside the region at this order`.
A layer the library refuses is left out of the picture and its error is shown under the status line, named `outline`, `AST MOC` or `CDS bracket`.
The empty Moc of a point is recorded in `docs/issues/c-library-quirks.md`.

The corpus's `.moc` files were produced by the CDS `moc` crate, which admits every cell the region overlaps, and its `.fullin.moc` files hold the cells the region wholly contains.
AST admits the cells whose centers the region contains, so its Moc lies between the two.
The status line's counts are the cells of the full-in set that AST's Moc lacks and the cells of AST's Moc outside the overlap set.
Both are zero for every corpus row whose AST Moc is not empty.
For the four rows covering the whole sky (`allsky`, `allsky-fillfactor`, `union-allsky` and `timeinterval-allsky`) AST's Moc is empty, so the below-full-in count is the 12 base cells and the above-overlap count is zero.
The cells between the two sets, outlined without a fill, are where the two rules can differ.

To print a document's string MOC from a shell, for a diff or to paste into Aladin, run `ast-plot-demo moc <document> <order>`.
It uses MinOrder equal to MaxOrder and exits; an unknown document name lists the 25 names.
The string MOC normalizes full parent cells, so lower orders may appear before the requested one.

The by-eye check against Aladin is made by hand, as the 3-D mode's is.
Press "Copy MOC", then in Aladin choose `File` > `Load MOC` (or paste the text into Aladin's command line as a MOC), load the same STC-S text as an overlay, and compare.

The drawing goes through `EguiGrf`, a `starlink_ast::grf::Grf` that turns a Plot's lines, markers and text into egui shapes and answers its text-size questions from egui's own font layout.
Like the C library's PGPLOT and PLplot backends, it erases whatever is under a label's box before drawing the label, so grid lines stop short of the labels drawn across them.

The crate is not a default member of the workspace, so a plain `cargo build` does not build egui.
Building it needs no system packages; on Linux it needs an X11 or Wayland desktop to run.
It is not published.

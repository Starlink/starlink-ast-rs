# STC-S regions and their MOCs in the egui demo: design

Status: approved by the user on 2026-12-03, with the two changes recorded under "Decisions after the builder check"; approach A was chosen by the user the same day.
Related: the StcsChan design, [`2026-12-02-stcschan-design.md`](2026-12-02-stcschan-design.md) ("The browser STC-S and MOC page (project 2)", whose cell-corner piece this design builds); the Plot3D design, [`2026-11-22-plot3d-design.md`](2026-11-22-plot3d-design.md) (the egui demo's 3-D mode); `crates/ast-plot-demo/README.md`.

## Intent

A way to look at the MOC the port makes of an STC-S region and compare it with Aladin's, cell by cell, so that the port's `StcsChan` reader and its `Moc` rasterization can be seen working.
It lives in `ast-plot-demo`, the egui window that already draws Plot grids, as a third group of cases beside the 2-D and 3-D grids.

The user's reason: to eyeball AST's MOC against Aladin.
The cells drawn must therefore be AST's own, from AST's HEALPix machinery, with no third-party geometry in the drawing path; otherwise the picture would not be evidence that AST is working.

## Goals

- An "STC-S" heading in the demo's Case menu listing every corpus document (`crates/starlink-ast/tests/fixtures/stcs/`) that reads to a Region on the sky, by its corpus name.
- For the chosen document: the STC-S text and the reader's warnings shown beside the picture; a sky grid in a projection chosen from the region's extent; the region's outline drawn through `Plot::draw_region_outline`, or, for a PointList, a marker at each point through `Plot::draw_mark`.
- A "MOC" toggle that draws AST's `Moc` of the region at an order chosen with a slider, every cell as a filled, outlined quadrilateral, as Aladin draws a MOC.
- A "CDS bracket" toggle, enabled for a document whose corpus row has `moc=<order>`, that overlays the cells of its `.fullin.moc` file (filled) and the cells its `.moc` file adds to them (outlined) at that order in a second color, with cells that fall outside the bracket (full-in cells AST lacks, AST cells outside the overlap set) marked, so the comparison Aladin would give is also visible in the window.
- "Copy MOC" buttons that put the MOC's string serialization, and its JSON one, on the clipboard for pasting into Aladin or MOCPy.
- A status line: the order, the number of cells (`MocLength`), the number of cells drawn and skipped, the counts of cells below the CDS full-in set and above the CDS overlap set, and the time `add_region` took.
- A command-line form, `ast-plot-demo moc <document> <order>`, that prints the string MOC and exits, so the same MOC can be produced without a desktop and the headless tests have a path through the program.
- In the library, one public method giving the sky boundary of a HEALPix cell, its corners and points along its edges, so the demo (and the browser page later) can draw cells from AST's own geometry.

## Non-goals

- Filling the region itself, the points, the second region and the overlap and inclusion verdicts of the browser page: that page's design, when its turn comes.
- Documents with no sky axes (time, spectral, redshift and Cartesian ones such as `time-spectral`, `box-cart2-units`): listed nowhere in this group.
  The `.error` documents likewise, and `geo-c`, whose GEO_C frame is an Earth frame that AST reads as a SkyFrame with System Unknown: a circle on the Earth, not on the sky, which no sky library draws.
- Filling a cell split across the projection's edge: such a cell keeps its outline, drawn through the Plot, and loses its fill, which is counted.
- Saving the MOC to a file from the window: the clipboard and the command line cover the use.
- Any change to what `StcsChan` reads or `Moc::add_region` computes.

## Anti-goals

- Cell geometry from `cdshealpix`, `moc` or any other crate in the drawing path.
  The CDS crates stay where they are: dev-dependencies of `starlink-ast` that validate tests.
  (The demo may use `cdshealpix` as a test oracle for the corner method, in a test only.)
- Drawing cells only where the CDS MOC has them, or using the CDS MOC to decide the projection, the extent or the order: the CDS overlay is a second layer over AST's picture, never its source.
- A fourth "representative region" list typed into the demo: the corpus is the list, so the demo and the C-verified fixtures cannot drift apart.

## Constraints

- `ast-plot-demo` is not a default workspace member, is not published, uses `eframe` 0.32 and needs an X11 or Wayland desktop to run; this machine has none, so the by-eye check stays with the user and every check that can run headless does.
- The demo compiles the corpus into the program as it compiles `cases.txt` and the FITS headers, with `include_str!` of `corpus.txt` and of each document the group lists; the fixture tree is the one mirrored into the C repository and is never edited for the demo.
- Rendered Rust docs carry no C file or line citations; the new library method has no C counterpart, so it gets no `#[doc(alias)]` and no `ledger.tsv` row, but a `CHANGELOG.md` entry under Unreleased.
- `Moc::set_max_order` fixes the order for the Moc's life, so a change of order makes a new `Moc`.
- The port's `add_region` at the default MinOrder misses small regions at low orders (`circle-error-range` has 0 cells at orders 6 and 8 and 118 at order 10; C's search does the same), and the corpus test sets MinOrder equal to MaxOrder for that reason.
  The demo does the same, with a checkbox to lift it.
- `add_region` at order 12 on the largest corpus region (`adass2010-figure1-nobox`, 24 929 cells) takes 0.5 s in a release build and 0.09 s at order 10; the slider runs from 3 to 12 and the MOC is recomputed when the slider is released, not while it moves.
- `AllSky` and the regions that simplify to it have an empty AST Moc at every order (defect 11 of the StcsChan defects report, upstream issue 116); the demo shows that honestly, with the CDS overlay showing the whole sky.

## Approaches considered

- **A. Cells through AST's own HEALPix (chosen).** Expose the corners of a cell as a public `Moc` method built on the private machinery the boundary mesh already uses; draw each cell of `get_cell` by projecting its four corners through the Plot's sky-to-graphics mapping.
  Costs a library API addition; gives the browser page the piece it needs.
- **B. Cells through `cdshealpix` in the demo.** The same drawing with corners from the CDS crate, AST supplying only the cell indices.
  No library change, but two HEALPix implementations in one picture, and nothing for the page.
  Rejected: the demo must show AST working.
- **C. Outline only.** Draw the Moc as a Region through `draw_region_outline` and export the text.
  Nothing new, but no cells, so the order slider shows little and the Aladin comparison is weak.
  Rejected for the same reason.

The user chose A because the demo has to demonstrate that AST is working properly.

## The design

### The library: a cell's boundary

`Moc::cell_boundary(order: i32, npix: i64, points_per_edge: usize) -> AstResult<Vec<[f64; 2]>>`, a public method on `Moc`, returns the ICRS (RA, Dec) in radians of points round the boundary of the nested HEALPix cell `npix` at `order`: the four corners, each followed by `points_per_edge - 1` points evenly spaced along the edge to the next corner in the HPX12 grid, so `4 * points_per_edge` points in all, in cyclic order round the cell, the first being the corner at grid offset (−½, −½) from the cell's center.
The corners are the cell's west, north, east and south vertices in that order, the reverse of the south, east, north, west order of cdshealpix's `nested::vertices`, which a test pins.
With `points_per_edge` 1 it is the four corners.
It is computed exactly as the boundary mesh computes corners today: `nested_to_xy` for the cell's grid position, offsets in the HPX12 grid, and the cached grid-to-ICRS mapping of `hpx12_grid_to_icrs(order)`, so a cell's public corners and the corners the boundary mesh uses for the same cell are the same numbers.
Errors: `order` outside 0..=27, `npix` outside the cell count of that order, or `points_per_edge` 0 give the error `add_cell` gives for the same inputs, or a `Badin`-class error for the zero.

Why edge points and not corners alone: `get_cell` walks the normalized MOC, in which four sibling cells are their parent, so a MOC at order 8 of a large region holds interior cells of order 0 to 7, and an all-sky MOC is the twelve order-0 cells, each about 58 degrees across.
A straight-edged quadrilateral through four corners misdraws such a cell under any projection; Aladin draws the edges curved, and so must the demo.
The boundary is in sky coordinates so the caller chooses the subdivision from the cell's size on its own picture.

It is an associated function in behavior (it needs no Moc state), but it lives on `Moc` so the cached mapping can be reused through `&self`; the builder decides whether `&self` or a free function serves better, and the demo calls it with the Moc it draws.

Tests, in `moc.rs` or the regions tests:
- For a sample of cells at orders 0, 4, 8 and 12 (the first, the last and some middle cells of each facet), every corner from `cell_boundary(.., 1)` matches the corresponding vertex from `cdshealpix::nested::vertices` to within 1e-4 / 2^order radian of angular separation, the corners sitting a hundred-thousandth of a cell inside the true corners as the mesh's do, after matching corners by nearest position since the two libraries order vertices differently.
- For every base cell at order 0 and the same kind of sample at orders 1, 3 and 8, the vertex nearest each corner, compared as unit vectors, gives the one fixed order west, north, east, south against cdshealpix's south, east, north, west, each pair within the same tolerance.
- For the same sample, a one-cell Moc's boundary mesh (`get_region_mesh` as the Region trait exposes it) consists of exactly those four corners.
- With `points_per_edge` 4, every point matches a point of `cdshealpix::nested::path_along_cell_edge` for the same cell and 4 segments per side to the same tolerance.
- The error cases.

### The demo: the case group

`cases_stcs.rs` (new) builds the "STC-S" group from `corpus.txt`: every row whose document reads, with StcsArea alone and ReportLevel 3, to a Region whose Frame has sky axes with a known System (a `SkyFrame`, or a `CmpFrame` holding one, which the reader produces for a space sub-phrase with time, spectral or redshift sub-phrases beside it; the sky Region is picked out of the compound as the browser-page note says).
A SkyFrame whose System is Unknown is what AST makes of the Earth frames GEO_C and GEO_D, and such a Region (`geo-c` today) is not on the sky and is left out; the test that pins the names records it as the one sky-axis document excluded and why.
At today's corpus that is about thirty documents; a test pins the names so the list changes only when the corpus does.
Each case carries: the corpus name, the STC-S text, the corpus `moc=<order>` if any and the `.moc` text with it, and the Region read with its warnings.

Reading uses the public API only (`StcsChan::from_string`, `set_stcs_area`, `Channel::read`, `warning_texts`), as the examples do.

### The demo: the picture

The Plot is built as the 2-D cases build theirs, from a FITS header read through `FitsChan`, so `build_plot`'s path is reused; the header is synthesized from the region:

- `CTYPE` `RA---xxx` and `DEC--xxx` in ICRS (`RADESYS = 'ICRS'`), whatever system the region's frame has: the Plot converts the region to its current Frame when it draws the outline, and the Moc's cells are ICRS already.
- The projection from the region's extent: TAN when the extent is under 30 degrees, ZEA under 150 degrees, AIT otherwise or when the region has no extent.
  `is_whole_sky` decides from `get_region_bounds` on the sky Region whether it covers the whole sky: fewer than two axes, a bound undefined (AllSky) or the declination bounds inverted; such a region has no extent, and `empty_reason`'s whole-sky test is the same `is_whole_sky`.
  Otherwise the center is the barycenter on the sphere of the region's boundary mesh (`region_mesh`): the normalized sum of its points' unit vectors.
  The extent is twice the largest angular distance from that center to a mesh point, so a region over a pole is centered on itself rather than on its bounds, which span every RA.
  This is the rule CDS uses to frame a MOC, MOCPy's `barycenter` and `largest_distance_from_coo_to_vertices`, built from AST's own mesh.
  A mesh whose unit vectors sum to almost nothing (a region symmetric about the sphere's center, such as a hemisphere) has no center, and the region has no extent.
  A negated region is drawn by its mesh, which is its boundary whatever Negated is, so `not` is a TAN field around the hole.
  The thresholds are the builder's to tune; the three projections are the spec's.
- `CRVAL` at the center (the sky's center, RA 0 Dec 0, for AIT with no extent), `CRPIX` at the center of a 1000 by 1000 pixel image, `CDELT` so the extent fills about 80 percent of the image, with AIT given the whole sky.
- The plot box is the image's pixel grid, as a header case with no box.

Drawing order on each frame: the grid (`draw_grid`), the region outline (`draw_region_outline`, in the Border color the demo's attribute field can change), then the MOC layers.
A PointList (`position` today) has no outline, so its points are drawn instead, each through `draw_mark` in the same color, with the point's position taken from the Region's own points (`region_points`) and converted into the Plot's current Frame through `convert_to`, since `draw_mark` takes positions in that Frame.
Each of the three layers after the grid (outline or markers, AST MOC, CDS bracket) is made separately, and one that the library refuses is left out of the picture with the library's error message in the status area, named for its layer, so a future document AST declines is shown as declined rather than hiding the layer; the grid is always drawn, since the header is the demo's own.
No document in today's group is refused.

### The demo: the MOC layers

The AST layer: a `Moc` with `MaxOrder` at the slider's order and `MinOrder` the same (checkbox "MinOrder = MaxOrder", on), `add_region(Or, region)`; then for each `i` in `0..moc_length()`, `get_cell(i)` gives `(order, npix)` and `cell_boundary(order, npix, n)` the boundary, with `n` chosen from the cell's size against the slider's order, `2^(slider order − cell order)` clamped to 2 through 16, so a coarse interior cell gets curved edges and a cell at the slider's order has one point midway along each edge.
The boundary points are transformed to graphics coordinates through the Plot's FrameSet (current to base, `transform` with `forward = false`) and painted with a translucent fill, an `epaint::Mesh` triangle fan about the mean of the cell's points, since a subdivided cell is not convex in general and epaint fills only convex paths, and a thin closed outline.
The painting goes through the egui backend's screen mapping: `EguiGrf` gains a public `to_screen` so the polygons land where the Grf's lines do, and the demo pushes the shapes after the Grf's own.

A cell's fill is skipped and counted when any boundary point transforms to `BAD_VALUE` or lies outside the plot box, or when, over the cyclic sequence of its graphics points, two consecutive points differ in x by more than half the plot box's width or in y by more than half its height (a cell split by the projection's seam, as an order-0 cell of an all-sky MOC is under AIT).
A cell straddling the seam always has two consecutive points on opposite edges of the plot, while a whole cell's consecutive points are at most half an edge apart, because every cell is drawn with at least two points per edge; a whole cell spanning most of the plot is therefore still filled.
A known limitation: on an AIT plot a cell straddling the seam above about 61 degrees of declination has a seam gap under half the box and is not detected, under this rule as under a total-span rule; no corpus document shows it, since AST's Moc of the whole-sky documents is empty and their CDS layer is the twelve base cells, whose seam jumps are at declination 41.8 degrees.
A skipped cell still gets its outline, drawn by the Plot through `draw_poly_curve` over its boundary points, which handles the seam and the curvature as the C library does, so the whole sky reads as twelve outlined cells and the fill shows only where a cell is whole.

The CDS bracket layer: the `.fullin.moc` and `.moc` texts read through `MocChan::from_string` and `Channel::read` into Mocs (checked: the corpus file `adass2010-figure1-nobox.moc` reads to 1583 cells at MaxOrder 8).
The full-in cells are drawn the same way as AST's in a second color, with an alpha low enough that overlap reads as a mixed color, and the cells the region only touches (`overlap` minus `fullin`) are outlined without a fill.
Cells outside the bracket are found with the Moc's own set operations: `add_region(CmpOperator::Xor, ..)` and `And` give the cells of the full-in set that AST's Moc lacks and the cells of AST's Moc that the overlap set lacks; both are drawn with a heavier outline, and both counts are zero for every corpus row whose AST Moc is not empty.
The checkbox is disabled, with the reason in its tooltip, for a document with `moc=-` or when the slider's order differs from the row's order, since the files hold one order.

The Moc for a (document, order, MinOrder flag) is cached in the app state so moving back to a seen order redraws without recomputing.

### Controls and export

In the top bar, beside the existing Case menu and attribute field: the "MOC" checkbox, the order slider (3 to 12, recomputed on release), "MinOrder = MaxOrder", "CDS bracket", and two buttons, "Copy MOC" and "Copy JSON", which call `egui::Context::copy_text` with `Moc::get_moc_string(false)` and `get_moc_string(true)`.
The status line under the picture gives the counts and the time named in Goals.
When the AST Moc has no cells it also says why in a few words: for a PointList, "0 cells: the point contains no cell center", since AST's search admits a cell only when the Region contains a test point of it, so a point region yields no cell, where Aladin and MOCPy give the smallest cell containing the point (recorded in `docs/issues/c-library-quirks.md`); for `AllSky` and the regions that simplify to it, the defect-11 note of Constraints.
The STC-S text and warnings sit in a side panel, read-only, with the corpus name as its title.

The command line: `ast-plot-demo moc <document> <order>` reads the named corpus document, builds the Moc as the window does (MinOrder equal to MaxOrder), writes `get_moc_string(false)` to standard output and exits 0; an unknown name or an unreadable document is reported on standard error with exit 1.
`cli.rs` gains the subcommand beside the existing header arguments; `--help` describes it.

### Tests, all headless

In `ast-plot-demo`:
- The STC-S group lists exactly the expected names (pinned), with `geo-c` asserted absent as the one sky-axis document excluded; every one reads and builds its Plot and grid through `LogGrf`, and the outline or markers and the AST Moc succeed for every one (an empty pinned list of refused documents, with the companion assertion that a refused document is reported, not dropped).
- `position` draws one marker and no outline, and its AST Moc has 0 cells with the status text above.
- For each document with `moc=<order>`, the AST layer's polygons at that order number `moc_length()`, fills plus skipped fills, and every corpus row's AST Moc lies within the CDS bracket read from its `.moc` and `.fullin.moc` files (the four whole-sky rows by name with their known shape); for `allsky` the CDS overlap layer has twelve cells, each with its boundary, some filled and the seam-straddling ones outlined through `draw_poly_curve` instead.
- The projection choice for three synthetic extents (5, 60 and 200 degrees) and for undefined bounds.
- The center and extent of `ellipse` (its center and its major-axis diameter), of a 1-degree circle over the pole (its center and its diameter), and of a hemisphere (no center, though not the whole sky).
- The `moc` subcommand on `polygon` at order 8 prints the same text as `get_moc_string(false)` of the Moc built in-process.
- The existing `fill_polygon` and shape tests of `EguiGrf` keep passing; `to_screen` gets a one-line test.

In `starlink-ast`: the `cell_boundary` tests above.

The by-eye check (cells where the outline is, the CDS bracket enclosing AST's cells, AllSky empty on the AST side) is the user's, as the README's 3-D section already says of that mode; the README's new section says what to look for.

### Documentation

- `crates/ast-plot-demo/README.md`: an "STC-S regions and MOCs" section: the group, the controls, what the colors mean, the `moc` subcommand, the Aladin workflow (copy the string MOC, load it in Aladin as a MOC, load the same STC-S text as an overlay, compare), and the AllSky caveat with its issue reference.
- `CHANGELOG.md` Unreleased, Added: `Moc::cell_boundary`.
- `PLAN.md`: a row for the demo in the tracker table that lists the FITS plotter and Plot3D, marked done when it lands, and a note under the browser-page project that its cell-corner piece exists.
- `docs/issues/c-library-quirks.md`: an entry recording that a Moc of a point Region is empty, where Aladin and MOCPy give the smallest cell containing the point, as a behavior to raise upstream rather than one the demo changes.

## Decisions after the builder check

Two questions came back from the builder check.
The first is settled here as the author's call; the second was put to the user, who decided it.

- Coarse cells. The normalized MOC returns merged parents, so a MOC at order 8 holds cells of order 0 upward and a straight quadrilateral misdraws the large ones.
  Settled by giving the library method points along each edge (`cell_boundary` with `points_per_edge`) rather than corners alone, with the demo choosing the subdivision from the cell's size; a cell the projection's seam splits keeps an outline through `draw_poly_curve` and loses only its fill.
  The alternative, splitting every cell down to the slider's order in the demo, is up to 786 432 polygons for the whole sky at order 8 and was rejected.
- Documents the library cannot draw. `geo-c` reads to a SkyFrame with an Unknown system, and `position` is a PointList.
  The user decided: `geo-c` is dropped, since GEO_C is an Earth frame and the circle is not on the sky, so the group's rule asks for a known System; `position` is drawn as a marker, and its empty Moc (AST admits a cell only when the Region contains a test point of it) is explained in the status line and recorded in the quirks document, the user's view being that a point ought in future to be represented as Aladin represents it, by the smallest cell containing it.
  The per-layer error display stays as a safety net for documents a future corpus may add.

## Left to the builder

- The exact colors and alphas, the slider widget, the side panel's width and the status line's wording.
- The TAN, ZEA and AIT thresholds and the 80 percent fill factor.
- Whether `cell_boundary` takes `&self` or is a free function in `regions::moc`, and the exact error construction.
- How the group's documents are compiled in (one `include_str!` per document in a generated or hand-maintained table, as `HEADERS` is today).
- The order of the panels and whether the STC-S text panel can be collapsed.

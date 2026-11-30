# ast-plot-demo

A window that draws the coordinate grid of a Starlink AST Plot through [egui](https://github.com/emilk/egui).

Pick one of the grid test cases from the "Case" menu.
Each is a FITS header, a plot box and some Plot attributes, the same cases `starlink-ast`'s grid tests draw.
Edit the attributes in the field beside it, in the C library's `astSet` syntax (`Grid=1,Labelling=interior,Colour(axes)=3`), and press Enter to redraw; "Reset" restores the case's own attributes.
The grid is redrawn to fill the window when it is resized, and follows the light or dark theme.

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

The drawing goes through `EguiGrf`, a `starlink_ast::grf::Grf` that turns a Plot's lines, markers and text into egui shapes and answers its text-size questions from egui's own font layout.
Like the C library's PGPLOT and PLplot backends, it erases whatever is under a label's box before drawing the label, so grid lines stop short of the labels drawn across them.

The crate is not a default member of the workspace, so a plain `cargo build` does not build egui.
Building it needs no system packages; on Linux it needs an X11 or Wayland desktop to run.
It is not published.

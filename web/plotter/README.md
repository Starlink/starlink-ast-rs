# The browser FITS plotter

A single HTML page that does what the AST library's [FITS plotter](https://starlink.eao.hawaii.edu/cgi-bin/ast/fplot.pl) page does, without a server: paste a FITS header, and it shows the header's coordinate grid, the header rewritten as FITS-WCS, and the FrameSet as AST Native text.
The work is `worker.js`, which follows `fplottest.f`, the Fortran program behind that page, on the `starlink-ast` npm package (`js/`), the Rust port of AST compiled to WebAssembly.
It imports from `starlink-ast` as any consumer's code does, so the page is also a worked example of the package.

## Building

```shell
tools/build_plotter.sh                         # builds the package, writes target/plotter/fits-plotter.html
tools/build_plotter.sh --test                  # and runs the page's Node tests, web/plotter/test/
tools/build_plotter.sh --reuse-package --test  # the same with js/dist as tools/build_js.sh left it
```

The build needs what `tools/build_js.sh` needs (rustup with the `wasm32-unknown-unknown` target, the pinned `wasm-bindgen-cli`, and `npm ci` in `js/`, which also installs esbuild), and `python3`.
esbuild bundles `worker.js` with the package's `dist/` into one classic script, and `webgl.js` into another defining the global `PlotterWebGL`; a warning from it fails the build.

The page is one file holding the HTML, the CSS, the JavaScript, the Worker's script, the WebGL view, the examples and the WebAssembly, so it opens from the file system by double-clicking it.

## Files

- `index.html`: the page, with markers the build replaces with the other files.
- `plotter.css`: its look, in light and dark mode.
- `worker.js`: the drawing Worker, an ES module importing from `starlink-ast`; the page makes its Worker from the bundled script's text and sends it the compiled module, so nothing is fetched.
- `plotter.js`: filling the inputs from an example, redrawing 400 ms after the last edit, and showing each output or the error that replaced it.
  It draws in a Worker (`worker.js`), so the page stays responsive: an edit stops a draw still running, and a draw that takes longer than 20 s is stopped and reported (a very small `Tol` or a very large `MinTick` can make a grid take minutes, in the C library too).
  A switch above the grid shows it in SVG, in Canvas or, for a 3-D grid, in WebGL, keeping each view drawn so that flicking between them is instant.
  For a 3-D grid it also shows the camera controls and asks the Worker to draw the grid again as they change, or, in WebGL, turns the WebGL view.
- `webgl_grf3d.js`: `CollectingGrf3D`, the Worker's backend for the WebGL view, which collects a `Plot3D`'s lines and texts as arrays rather than drawing them.
- `webgl.js`: `WebGLView`, which draws that geometry on a canvas and turns it on the GPU.
- `examples.txt`: nine examples, the eight of the CGI page and `CUBE`, a 3-D header; read by the build, which gives them to the page and the tests as JSON, and by `tools/oracle_fixtures/fits_plotter_probe.c`, which runs `fplottest.f`'s steps on the C library to make the tests' fixtures.
- `test/`: the Node tests and the C library's outputs they compare with, in `test/fixtures/`.

## 3-D headers

When the header's current Frame has three axes, as for the `CUBE` example, the page draws a 3-D grid (a `Plot3D`).
The Worker keeps the `Scene` the grid was drawn into, so turning the grid projects that scene again from the new viewpoint without reading the header again.

Camera controls show above a 3-D grid, and only there:

- drag on the grid to turn it: moving right lowers the azimuth by half a degree per pixel, and moving down raises the eye by half a degree per pixel, up to 89 degrees above or below;
- the mouse wheel zooms, scrolling up zooming in, by a factor of 1.1 for every 50 units of `deltaY` (so a trackpad's small deltas zoom smoothly), from 0.2 to 10 times the first view;
- **Perspective** switches between a perspective and an orthographic view;
- **Reset view**, or a double-click on the grid, returns to the viewpoint the grid was first drawn from.

The SVG keeps the aspect ratio of the projected view: it is the largest box of that aspect ratio within the width and height asked for, so the grid is letterboxed rather than stretched.
Text is drawn screen-aligned, every label facing the viewer at the size it would have facing the camera at its depth, so that it stays readable however the grid is turned and fits the gap the grid left for it, unlike the oracle's reference SVGs, whose text lies in the plane of its face.
The grid is recorded at `legibleScale` of the automatic window, at which a character is a fiftieth of the window high, so text facing the viewer is drawn at the page's normal font size, rather than at the oracle's 200 mm per world unit, at which it is a few pixels high.
The FITS-WCS and Native outputs are those of the header, as for a 2-D one.

### The WebGL view

Switched to WebGL, the page asks the Worker once for the grid's geometry: the Worker draws the `Plot3D` again through `CollectingGrf3D`, which measures text with the browser's sans-serif font on an `OffscreenCanvas`, as high as the recorded scene's characters, and lays it out as the library's 3-D backends do.
It sends the lines, markers and texts as arrays, with the automatic window, the cube's center and the automatic orbit's distance.
From then on the controls turn the view on the GPU with no message to the Worker, through the same camera as the SVG view's, so the two views show the grid from the same viewpoint; switching back to SVG projects the viewpoint the WebGL view was turned to.
Collecting the geometry runs to the same 20 s limit as a draw, and an edit stops it as it stops a draw; a redraw in WebGL keeps the grid shown until the new grid's geometry replaces it.

The views draw text differently.
In WebGL, a text lies in its own plane, as a texture of the strings drawn in the font it was measured in, so it is foreshortened as its face turns away and is unreadable edge-on.
As the library's 3-D backends do, a text seen from behind is drawn spun about its up vector, and one seen upside down spun about its normal, each with its justification changed so that it keeps its place, so text always reads left to right; the Worker lays out all four boxes of each text, and the view picks one per text as it turns.
A label lying across the screen's up direction therefore turns over as the view passes that angle, in both views.
Each box is placed as the SVG view draws the text: one justified at its bottom (`M`), as the Plot3D justifies its axis labels, sits on its baseline, where the box the library measures text with would centre it over the tick labels.
The colours are those of `SvgGrf`, PLplot's colour map 0 on black.
Browsers draw WebGL lines one pixel wide whatever width is asked for, so the `Width` attribute has no effect, and lines are a device pixel wide, thinner than in SVG on a high-density screen.
A browser that gives the page no WebGL context, or a Worker no `OffscreenCanvas` to measure text on, stays in SVG and says so, and the WebGL option is disabled, with the reason as its tooltip.

The C library's 2-D plot draws only the first two axes of the cube's 3-D Frame, so the cube's fixture is an ordinary 2-D grid that the page's 3-D SVG is not compared with; the tests compare the cube's SVG with `js/test/expected/plot/plotter_cube.svg`, which the Rust library draws natively by the page's steps (`crates/ast-js/tests/expected_plot.rs`).
They match byte for byte but for positions, which may differ by the hundredth of a pixel they are written to: the native and WebAssembly builds use different maths libraries, which can differ in the last bit.
For the same reason the FrameSets and grids of the AITOFF and HPX examples are compared with C's to within rounding (`WASM_ATAN2_RELAXED` in `test/compare.test.mjs`), and byte for byte in the native build (`crates/ast-js/tests/test_plotter_fixtures.rs`).

## Drawn with SVG, Canvas or WebGL

The switch above the grid shows it drawn by each of the package's backends: **SVG**, by `SvgGrf`; **Canvas**, by `CanvasGrf`; and, for a 3-D grid only, **WebGL**.
An edit always has the Worker draw the SVG, which is what the page falls back to; the Canvas or WebGL view is asked for after it when it is the one shown, and the grid shown stays until it comes.
Each view, once drawn, is kept until the next edit, and the SVG and Canvas views until the grid is turned, so flicking between views asks the Worker for nothing; the three views of a 3-D grid share its camera.
The status line names the view shown and the time it took to draw, from the edit for the first view drawn after one.
Drawing the Canvas or WebGL view runs to the 20 s limit too: the Worker is then stopped, and the grid stays in SVG until the next edit.

### The Canvas view

The page asks the Worker for it, which draws the grid on an `OffscreenCanvas` the size of the grid's box in device pixels and sends it back as an `ImageBitmap`, so the library never runs on the page's thread and the time limit can stop it.
A 2-D grid is drawn in pixels, with the graphics box and character height the SVG view's equal-aspect layout gives it, so the two views overlay; a 3-D grid's scene is projected through `CanvasGrf` with `unitSquare`, from the same viewpoint and onto the same letterboxed box as the SVG view's.
The colours are `SvgGrf`'s, PLplot's colour map 0 on black, text is 14 pixels high at `Size` 1 in the browser's sans-serif font, and each text is drawn over its box filled black, as `SvgGrf` clears under text.
A Worker with no `OffscreenCanvas`, or one with no 2-D context, cannot draw the view, and the reply says so: the Canvas option is disabled, with the reason as its tooltip, and the status line says it once.

## How it is checked

`test/compare.test.mjs` runs the bundled Worker script, the bytes the page runs, in Node.
It compares the three outputs with the C library's, byte for byte, for the nine examples and nine other cases, except three outputs that show a port defect, named in `PLOTTER_EXCLUDED` with the reason, and the cube's SVG, compared as above; the page draws with three `SvgGrf` settings the comparison leaves off (text drawn over a cleared box, an equal-aspect square with text sized to it, and points placed to a hundredth of a pixel rather than rounded to whole pixels, so curves are drawn smooth).
It also checks the size limits, the 3-D view's projections, and a date axis, whose tick spacing reads the clock.
`test/page.test.mjs` runs `plotter.js` with stand-ins for the page, its Worker and the WebGL view, and checks that a Worker reporting an internal error is replaced and the next draw shows, that each view is asked for once and flicking back to it asks for nothing, that turning a grid in Canvas asks for one bitmap at a time and the three views share the camera, and that the page goes back to SVG when a view fails, runs past the time limit, or Canvas or WebGL is missing.
`test/canvas_view.test.mjs` draws a 2-D and a 3-D grid on a recording stand-in for an `OffscreenCanvas` and checks where the Worker puts them, at fractional pixel ratios too, and that each text is drawn over a cleared box.
`test/webgl_grf3d.test.mjs` draws the cube through `CollectingGrf3D` measuring text by `LogGrf3d`'s character model, and checks that the calls it leads the `Plot3D` to make are those `LogGrf3d` logs for the same grid (`js/test/expected/plot/cube.log3d`), so the text boxes are the library's; that it collects what those calls drew, with each text's four boxes; and that the Worker sends the geometry of the grid it plotted.
CI builds the page from the package and runs them on Node 24 and 26; the page in a browser, the turning of a 3-D grid and the WebGL view are checked by eye.

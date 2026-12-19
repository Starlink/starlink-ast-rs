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
esbuild bundles `worker.js` with the package's `dist/` into one classic script, and a warning from it fails the build.

The page is one file holding the HTML, the CSS, the JavaScript, the Worker's script, the examples and the WebAssembly, so it opens from the file system by double-clicking it.

## Files

- `index.html`: the page, with markers the build replaces with the other files.
- `plotter.css`: its look, in light and dark mode.
- `worker.js`: the drawing Worker, an ES module importing from `starlink-ast`; the page makes its Worker from the bundled script's text and sends it the compiled module, so nothing is fetched.
- `plotter.js`: filling the inputs from an example, redrawing 400 ms after the last edit, and showing each output or the error that replaced it.
  It draws in a Worker (`worker.js`), so the page stays responsive: an edit stops a draw still running, and a draw that takes longer than 20 s is stopped and reported (a very small `Tol` or a very large `MinTick` can make a grid take minutes, in the C library too).
  For a 3-D grid it also shows the camera controls and asks the Worker to project the grid again as they change.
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

The C library's 2-D plot draws only the first two axes of the cube's 3-D Frame, so the cube's fixture is an ordinary 2-D grid that the page's 3-D SVG is not compared with; the tests compare the cube's SVG with `js/test/expected/plot/plotter_cube.svg`, which the Rust library draws natively by the page's steps (`crates/ast-js/tests/expected_plot.rs`).

## How it is checked

`test/compare.test.mjs` runs the bundled Worker script, the bytes the page runs, in Node.
It compares the three outputs with the C library's, byte for byte, for the nine examples and nine other cases, except three outputs that show a port defect, named in `PLOTTER_EXCLUDED` with the reason, and the cube's SVG, compared as above; the page draws with two `SvgGrf` settings the comparison leaves off (text drawn over a cleared box, and an equal-aspect square with text sized to it).
It also checks the size limits, the 3-D view's projections, and a date axis, whose tick spacing reads the clock.
`test/page.test.mjs` runs `plotter.js` with stand-ins for the page and its Worker, and checks that a Worker reporting an internal error is replaced and the next draw shows.
CI builds the page from the package and runs both on Node 24 and 26; the page in a browser, and the turning of a 3-D grid, are checked by eye.

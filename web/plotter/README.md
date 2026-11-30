# The browser FITS plotter

A single HTML page that does what the AST library's [FITS plotter](https://starlink.eao.hawaii.edu/cgi-bin/ast/fplot.pl) page does, without a server: paste a FITS header, and it shows the header's coordinate grid, the header rewritten as FITS-WCS, and the FrameSet as AST Native text.
The work is `crates/ast-plotter-wasm`, which follows `fplottest.f`, the Fortran program behind that page, on the Rust port of AST compiled to WebAssembly.

## Building

```shell
tools/build_plotter.sh --smoke   # every example and a date axis drawn in Node through the page's
                                 # worker code, the cube projected again from other viewpoints,
                                 # and a new instance after a trap
tools/build_plotter.sh           # writes target/plotter/fits-plotter.html
```

The build needs rustup with the `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`), `wasm-bindgen-cli` of the version `crates/ast-plotter-wasm/Cargo.toml` pins (the script names the install command if it is missing), `python3`, and `node` for `--smoke`.
It uses rustup's `cargo` even when another Rust is first on `PATH`.

The page is one file holding the HTML, the CSS, the JavaScript, the examples and the WebAssembly, so it opens from the file system by double-clicking it.

## Files

- `index.html`: the page, with markers the build replaces with the other files.
- `plotter.css`: its look, in light and dark mode.
- `worker.js`: the drawing Worker's code, which the smoke test also runs.
- `plotter.js`: filling the inputs from an example, redrawing 400 ms after the last edit, and showing each output or the error that replaced it.
  It draws in a Worker (`worker.js`), so the page stays responsive: an edit stops a draw still running, and a draw that takes longer than 20 s is stopped and reported (a very small `Tol` or a very large `MinTick` can make a grid take minutes, in the C library too).
  For a 3-D grid it also shows the camera controls and asks the Worker to project the grid again as they change.
- `examples.txt`: nine examples, the eight of the CGI page and `CUBE`, a 3-D header; read by the build, by `crates/ast-plotter-wasm`'s tests and by `tools/oracle_fixtures/fits_plotter_probe.c`, which runs `fplottest.f`'s steps on the C library to make those tests' fixtures.

## 3-D headers

When the header's current Frame has three axes, as for the `CUBE` example, the page draws a 3-D grid (a `Plot3D`).
The WebAssembly keeps the 3-D scene the grid was drawn from, so turning the grid projects that scene again from the new viewpoint without reading the header again.

Camera controls show above a 3-D grid, and only there:

- drag on the grid to turn it: moving right lowers the azimuth by half a degree per pixel, and moving down raises the eye by half a degree per pixel, up to 89 degrees above or below;
- the mouse wheel zooms, scrolling up zooming in, by a factor of 1.1 for every 50 units of `deltaY` (so a trackpad's small deltas zoom smoothly), from 0.2 to 10 times the first view;
- **Perspective** switches between a perspective and an orthographic view;
- **Reset view**, or a double-click on the grid, returns to the viewpoint the grid was first drawn from.

The SVG keeps the aspect ratio of the projected view: it is the largest box of that aspect ratio within the width and height asked for, so the grid is letterboxed rather than stretched.
Text is drawn screen-aligned, every label facing the viewer at the size it would have facing the camera at its depth, so that it stays readable however the grid is turned and fits the gap the grid left for it, unlike the oracle's reference SVGs, whose text lies in the plane of its face.
The grid is recorded at `starlink_ast::grf::legible_scale` of the automatic window, at which a character is a fiftieth of the window high, so text facing the viewer is drawn at the page's normal font size, rather than at the oracle's 200 mm per world unit, at which it is a few pixels high.
The FITS-WCS and Native outputs are those of the header, as for a 2-D one.

The C library's 2-D plot draws only the first two axes of the cube's 3-D Frame, so the cube's fixture is an ordinary 2-D grid that the port's 3-D SVG is not compared with; the tests compare the cube's SVG with the Rust projector's own drawing at the first viewpoint.

## How it is checked

`crates/ast-plotter-wasm`'s tests compare its three outputs with the C library's, byte for byte, for the nine examples and nine other cases, except seven outputs that show port defects, named in `PLOTTER_EXCLUDED` with their reasons, and the cube's SVG, compared with the projector's as above; the page draws with two `SvgGrf` settings the comparison leaves off (text drawn over a cleared box, and an equal-aspect square with text sized to it).
The page itself is checked by eye.
The smoke test and the page need Node, rustup and the pinned `wasm-bindgen-cli`, so they are run by hand; CI builds the WebAssembly and runs the native tests only, and the turning of a 3-D grid is checked by eye.

# starlink-ast-egui

Draws the coordinate grids of [`starlink-ast`](https://crates.io/crates/starlink-ast), the Rust port of the Starlink AST library for world coordinate systems, in programs whose interface is built with [egui](https://crates.io/crates/egui).

`starlink-ast` draws a Plot through a small interface to a graphics system, its `Grf` trait.
`EguiGrf` implements it for egui: text is laid out with egui's own fonts, and the result is a list of egui shapes to paint.

```toml
[dependencies]
egui = "0.38"
starlink-ast = "0.2"
starlink-ast-egui = "0.1"
```

```rust,ignore
let graphics = [margin, margin, rect.width() - margin, rect.height() - margin];
let mut plot = Plot::new(&wcs, graphics, [0.5, 0.5, nx + 0.5, ny + 0.5])?;
let mut grf = EguiGrf::new(ui.ctx(), rect, foreground, background);
plot.draw_grid(&mut grf)?;
ui.painter().extend(grf.into_shapes());
```

[`examples/grid.rs`](https://github.com/Starlink/starlink-ast-rs/blob/main/crates/starlink-ast-egui/examples/grid.rs) is a whole program that draws the grid of a FITS header in a window; run it from a copy of the repository with `cargo run -p starlink-ast-egui --example grid`.
The [documentation](https://docs.rs/starlink-ast-egui) covers the coordinates, the colors and Plot3D.

## Versions

egui's types are in this crate's interface, and egui makes several breaking releases a year, so this crate has its own version and its own minimum version of Rust, that of the egui release it uses.

| `starlink-ast-egui` | `egui` | `starlink-ast` | Rust |
| --- | --- | --- | --- |
| 0.1 | 0.38 | 0.2 | 1.95 |

To write SVG instead, no other crate is needed: `starlink-ast` has `SvgGrf`.

## License

Copyright 2026 Association of Universities for Research in Astronomy (AURA).
The crate is distributed under the GNU Lesser General Public License, version 3 or later, like the C library that `starlink-ast` is ported from.

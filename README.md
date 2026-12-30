# AST -- World Coordinate Systems Library... in Rust

The Starlink [AST library](https://starlink.eao.hawaii.edu/starlink/AST) provides
a comprehensive range of facilities for
attaching world coordinate systems to astronomical data, for
retrieving and interpreting that information in a variety of formats,
including FITS-WCS, and for generating graphical output based on it.

This library should be of interest to anyone writing astronomical
applications which need to manipulate coordinate system data,
especially celestial or spectral coordinate systems.
AST is portable and environment-independent.

This repository is a project to create a from-scratch rewrite of the C library in Rust, retaining a thin C wrapper that will enable existing users to link against it without changing their code.
It has been created almost entirely using large-language model coding agents such as Anthropic Claude and OpenAI Codex, with human guidance.
For background on the motivation for the port see [DMTN-349](https://dmtn-349.lsst.io).

## Building

Requires a Rust toolchain and no C compiler. The minimum supported Rust version is pinned in `rust-toolchain.toml`.

```shell
cargo build                    # build the default crates
cargo build --workspace        # build everything including oracle test/bench stubs
```

## Running Tests

Tests are organised into tiers. Tiers 1 and 2 run on every build with no extra setup:

```shell
cargo test -p starlink-ast                         # tier 1+2: all Rust unit and integration tests
cargo test -p starlink-ast --test domain_frames    # one area's test program
cargo test -p starlink-ast --test domain_frames test_skyframe::  # one test file
```

Each file in `crates/starlink-ast/tests/` is a module of one of a few test
programs, one per area (`tests/<area>/main.rs`), and its tests are named
`<file>::<test>`.
A new test file must be added to its area's `main.rs`; `test_area_membership`
fails until it is.

Tiers 3 and 4 require the reference C library submodule:

```shell
git submodule update --init reference/starlink-ast
cargo test -p ast-ffi-tests                  # tier 3: C tests vs Rust libast
cargo test -p ast-oracle-tests               # tier 4: bit/ULP comparison
```

### Lints and Formatting

Both are CI gates:

```shell
cargo clippy --workspace -- -D warnings
cargo fmt --all -- --check
```

## Generating Documentation

```shell
cargo doc --workspace --no-deps --open
```

This builds rustdoc for all crates and opens the result in a browser. The `starlink-ast` crate contains the public Rust API.

## JavaScript and TypeScript

The npm package `starlink-ast`, in `js/`, is the port compiled to WebAssembly with TypeScript definitions, for browsers and Node: [js/README.md](js/README.md) documents it.
`tools/build_js.sh` builds it from the `ast-js` crate into `js/dist`; it needs the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` at the version `Cargo.toml` pins, Node 24 or newer, and `npm ci` run in `js/`, and with `--test` and `--typecheck` it runs the package's Node tests and type-checks the README's examples.
With the binaryen release that `tools/install_binaryen.sh` installs first on `PATH`, it optimizes the module with `wasm-opt`, as CI and the release do.

## Demos

Two demonstrations draw with the port, and each has its own README with the full instructions.

- The egui window, `crates/ast-plot-demo`, draws Plot grids, 3-D grids, and STC-S regions with their MOCs.
  It is not a default workspace member, so run it with `cargo run -p ast-plot-demo --release`; [crates/ast-plot-demo/README.md](crates/ast-plot-demo/README.md) describes the cases, the MOC controls, and the gestures.
- The browser FITS plotter, `web/plotter`, is a single HTML page built on the npm package, `js/`, and a worked example of it.
  Build it with `tools/build_plotter.sh`, which writes `target/plotter/fits-plotter.html` for a browser to open from the file system; [web/plotter/README.md](web/plotter/README.md) lists the toolchain it needs (what `tools/build_js.sh` needs, and `python3`).

## Repository Layout

```
starlink-ast-rs/
├── crates/
│   ├── starlink-ast/      # pure-Rust idiomatic API
│   │   └── vendor/        # ast_err.msg, which build.rs turns into the error codes
│   ├── starlink-ast-capi/ # cdylib; re-exports ast.h symbols
│   ├── starlink-ast-egui/ # draws Plots in an egui program; a published crate of its own
│   ├── ast-plot-demo/     # egui demo window (see "Demos")
│   ├── ast-js/            # the npm package's WebAssembly (see "JavaScript and TypeScript")
│   ├── ast-ffi-tests/     # tier 3: C tests vs Rust libast
│   ├── ast-oracle-tests/  # tier 4: bit/ULP comparison
│   └── ast-bench/         # tier 5: transform benchmarks
├── js/                    # the npm package, built by tools/build_js.sh
├── web/plotter/           # the browser FITS plotter's page, on the npm package, built by tools/build_plotter.sh
├── reference/             # git submodule (optional, for tier 3+4)
└── docs/                  # design specs and implementation plans
```

## Releasing

A user-visible change to a published package comes with a news fragment, which [docs/news-fragments.md](docs/news-fragments.md) describes, and [CHANGELOG.md](CHANGELOG.md) links to each package's changelog.
[docs/releasing.md](docs/releasing.md) is the release checklist, including the `cargo semver-checks` run that decides the version bump.

## License

Copyright 2026 Association of Universities for Research in Astronomy (AURA).
This repository is distributed under the GNU Lesser General Public License, version 3 or later, the license of the C library it ports; the text is in [LICENSE](LICENSE).
[COPYRIGHT](COPYRIGHT) lists the copyright holders of the C library and of the C sources the crate carries.

## Documentation for the Classical Interface

Full documentation of the C and Fortran versions is available in the Starlink User Notes:

- [SUN/210](https://starlink.eao.hawaii.edu/devdocs/sun210.htx/sun210.html) -- Fortran documentation
- [SUN/211](https://starlink.eao.hawaii.edu/devdocs/sun211.htx/sun211.html) -- C documentation
- [doi:10.1016/j.ascom.2016.02.003](https://doi.org/10.1016/j.ascom.2016.02.003) for an overview of the library in Astronomy & Computing.

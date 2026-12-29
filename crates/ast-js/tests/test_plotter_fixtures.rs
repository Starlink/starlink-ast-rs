// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Two of the browser plotter's examples, read and drawn natively by the
//! steps of `web/plotter/worker.js`, against the C library's outputs in
//! `web/plotter/test/fixtures/`, byte for byte.
//!
//! WebAssembly's `atan2` differs from the native one in the last bit at the
//! position these headers give, so `web/plotter/test/compare.test.mjs` holds
//! the page to C's outputs only to the rounding error that makes
//! (`WASM_ATAN2_RELAXED`). This test holds the library to them exactly.

use std::path::Path;

use ast_js::fits::{new_fitschan, put_card_array, read};
use ast_js::objects::{Wrapped, to_native};
use ast_js::plot::{new_plot, svg_options};
use starlink_ast::AnyObject;
use starlink_ast::grf::SvgGrf;
use starlink_ast::plot::Draw;

/// A file under `web/plotter/`.
fn plotter_file(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/plotter")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The Plot settings and the cards of an example of `examples.txt`.
fn example(name: &str) -> (String, Vec<String>) {
    let text = plotter_file("examples.txt");
    let mut lines = text
        .lines()
        .skip_while(|line| *line != format!("== {name}"))
        .skip(1)
        .take_while(|line| !line.starts_with("== "));
    let settings = lines.next().unwrap().strip_prefix("-- settings: ").unwrap();
    assert_eq!(lines.next(), Some("-- version:"));
    (settings.to_string(), lines.map(str::to_string).collect())
}

/// `graphicsBox` of `worker.js`, for a plot box no taller than it is wide:
/// the unit square less 5% on each side, narrowed to the plot box's aspect
/// ratio, in single precision.
fn graphics_box(pbox: &[f64; 4]) -> [f64; 4] {
    let mut g = [0.0_f32, 0.0, 1.0, 1.0];
    let margin = 0.05_f32;
    g[0] += margin;
    g[2] -= margin;
    g[1] += margin;
    g[3] -= margin;
    let asp = (((pbox[3] - pbox[1]) as f32) / ((pbox[2] - pbox[0]) as f32)).abs();
    assert!((0.2..=1.0).contains(&asp));
    let delta = ((1.0 - asp) * (g[3] - g[1])) / 2.0;
    g[3] -= delta;
    g[1] += delta;
    g.map(f64::from)
}

/// Asserts that `got` is the fixture `name`, naming the first line that is
/// not.
fn assert_fixture(name: &str, got: &str) {
    let want = plotter_file(&format!("test/fixtures/{name}"));
    if got != want {
        let line = got.lines().zip(want.lines()).position(|(g, w)| g != w);
        let n = line.unwrap_or_else(|| got.lines().count().min(want.lines().count()));
        panic!(
            "{name} line {}:\n port: {:?}\n    C: {:?}",
            n + 1,
            got.lines().nth(n),
            want.lines().nth(n)
        );
    }
}

#[test]
fn the_native_library_matches_c_where_wasm_rounds_differently() {
    for (name, naxis2) in [("AITOFF", 300.0), ("HPX", 200.0)] {
        let (settings, cards) = example(name);
        let mut chan = new_fitschan("").unwrap();
        put_card_array(&mut chan, &cards).unwrap();
        let Some(Wrapped::FrameSet(frameset)) = read(&mut chan).unwrap() else {
            panic!("{name}: expected a FrameSet");
        };
        let case = name.to_lowercase();

        let object = AnyObject::FrameSet((*frameset).clone());
        assert_fixture(
            &format!("{case}.ast"),
            &to_native(&object, None, None).unwrap(),
        );

        let pbox = [0.5, 0.5, 300.5, naxis2 + 0.5];
        let mut plot = new_plot(frameset.as_ref(), &graphics_box(&pbox), &pbox, &settings).unwrap();
        let options = svg_options(
            Some(600.0),
            Some(600.0),
            None,
            Some(false),
            Some(false),
            Some(false),
        )
        .unwrap();
        let mut svg = SvgGrf::new(Vec::new(), options).unwrap();
        plot.draw_grid(&mut svg).unwrap();
        let svg = String::from_utf8(svg.finish().unwrap()).unwrap();
        assert_fixture(&format!("{case}.svg"), &svg);
    }
}

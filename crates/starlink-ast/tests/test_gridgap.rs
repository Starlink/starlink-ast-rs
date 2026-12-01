// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! No grid line is drawn across a gap in the sky.
//!
//! Ported from `reference/starlink-ast/ast_tester/testgridgap.c`.
//! The grids of Starlink/ast issue 114 (Galactic and FK5 over an HPX image
//! of the whole sky, FK5 over the CHIPASS HPX image, whose facets are
//! turned through 45 degrees, and FK5 over an Aitoff image of the whole
//! sky), and the Galactic and FK5 grids over a whole-sky HPX image with an
//! oblique reference point, which moves the facet gaps so that a hop across
//! one is about as long as the segments either side, are drawn into a
//! backend that records every polyline. Each straight segment drawn must be
//! a fair drawing of the curve it stands for:
//!
//! - its middle, or a point just round it, is on the sky (some lines run
//!   along the edge of a facet); a segment across the gap between two HPX
//!   facets has none of them on the sky.
//! - the sky distance from one end to the other by way of its middle is
//!   close to the direct distance between the ends; a segment between the
//!   two sides of the seam at the edge of the Aitoff ellipse lies inside the
//!   ellipse, so every point of it is on the sky, but its ends are close
//!   together on the sky while its middle is far from both.
//!
//! A segment shorter than the length below which the library draws a
//! segment straight whatever lies under it (the square root of half of the
//! Tol attribute, as a fraction of the longer side of the graphics box) is
//! not checked: a curve that short is within the tolerance already, so a
//! gap narrower than that may be crossed by design.
//! The graphics box is the C program's: 0.1 to 0.9 shrunk on one axis to
//! the image's aspect ratio, rounded to single precision from a double
//! product, which differs in the last bit from `testgrid.c`'s box.
//! Divergences from the C:
//!
//! - The Plot is given the title the other grid tests use; `DrawTitle=0`
//!   keeps it off the page, as in the C, which sets no title.
//! - `Grf=1` is not set: the port draws through the backend it is given.

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::frames::Frame;
use starlink_ast::mappings::Mapping;
use starlink_ast::plot::Draw;

use crate::common::plot::{RecordingGrf, fixture_plot_boxed, testgridgap_gbox};

/// The grids to draw: a header under `fixtures` and the System of the Plot.
const CASES: &[(&str, &str)] = &[
    ("wcsconv/inputs/hpx-wholesky.head", "Galactic"),
    ("wcsconv/inputs/hpx-wholesky.head", "FK5"),
    ("wcsconv/inputs/hpx-chipass.head", "FK5"),
    ("wcsconv/inputs/ait-wholesky.head", "FK5"),
    ("plot/proj/hpx-oblique.head", "Galactic"),
    ("plot/proj/hpx-oblique.head", "FK5"),
];

/// The offsets from a segment's middle at which it is tried for the sky.
const DX: [f64; 5] = [0.0, 0.002, -0.002, 0.0, 0.0];
const DY: [f64; 5] = [0.0, 0.0, 0.0, 0.002, -0.002];

/// Draws one grid and describes what is wrong with it, if anything.
fn check_grid(head: &str, system: &str) -> Option<String> {
    let attr = format!(
        "System={system},Border=0,NumLab=0,TextLab=0,DrawTitle=0,MajTickLen=0,MinTickLen=0"
    );
    let mut plot = fixture_plot_boxed(head, &attr, "", None, testgridgap_gbox);
    let mut grf = RecordingGrf::new();
    if let Err(e) = plot.draw_grid(&mut grf) {
        return Some(format!(
            "{system} grid over {head}: an error was reported: {e}"
        ));
    }

    // The ends of each straight line drawn, in graphics coordinates.
    let (mut xa, mut ya, mut xb, mut yb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for poly in &grf.polylines {
        for w in poly.windows(2) {
            xa.push(w[0].0);
            ya.push(w[0].1);
            xb.push(w[1].0);
            yb.push(w[1].1);
        }
    }
    let nline = xa.len();
    if nline == 0 {
        return Some(format!("{system} grid over {head}: no lines were drawn"));
    }

    // The length below which a segment is drawn straight whatever lies
    // under it, converted from the Tol attribute as the library converts
    // it; the box sides are differences of the single-precision box, as in
    // the C.
    let gbox = plot.graphics_box();
    let w = gbox[2] as f32 - gbox[0] as f32;
    let h = gbox[3] as f32 - gbox[1] as f32;
    let limit = 0.5f64.sqrt() * plot.tol() * f64::from(if w > h { w } else { h });

    // A line is on the sky if its middle, or a point just round its middle,
    // transforms to a good sky position.
    let mut on_sky = vec![false; nline];
    let (mut lonm, mut latm) = (Vec::new(), Vec::new());
    for k in 0..5 {
        let x: Vec<f64> = (0..nline).map(|i| 0.5 * (xa[i] + xb[i]) + DX[k]).collect();
        let y: Vec<f64> = (0..nline).map(|i| 0.5 * (ya[i] + yb[i]) + DY[k]).collect();
        let (lon, lat) = plot.tran2(&x, &y, true).unwrap();
        for i in 0..nline {
            if lon[i] != BAD_VALUE {
                on_sky[i] = true;
            }
        }
        if k == 0 {
            lonm = lon;
            latm = lat;
        }
    }
    let (lona, lata) = plot.tran2(&xa, &ya, true).unwrap();
    let (lonb, latb) = plot.tran2(&xb, &yb, true).unwrap();

    // Count the lines across a gap, and the lines whose way round through
    // the middle is far longer than the direct sky distance between the
    // ends. A fair straight line has its middle close to the curve between
    // its ends, so the two distances are nearly equal; a line across a seam
    // has ends that nearly coincide on the sky and a middle a long way from
    // them.
    let (mut ngap, mut nseam) = (0, 0);
    for i in 0..nline {
        if (xb[i] - xa[i]).hypot(yb[i] - ya[i]) < limit {
            continue;
        } else if !on_sky[i] {
            ngap += 1;
        } else if lona[i] != BAD_VALUE && lonb[i] != BAD_VALUE && lonm[i] != BAD_VALUE {
            let pa = [lona[i], lata[i]];
            let pb = [lonb[i], latb[i]];
            let pm = [lonm[i], latm[i]];
            let direct = plot.distance(&pa, &pb).unwrap();
            let via = plot.distance(&pa, &pm).unwrap() + plot.distance(&pm, &pb).unwrap();
            if direct != BAD_VALUE && via != BAD_VALUE && via > 2.0 * direct + 0.01 {
                nseam += 1;
            }
        }
    }
    (ngap > 0 || nseam > 0).then(|| {
        format!(
            "{system} grid over {head}: {ngap} of the {nline} lines cross a gap in the sky \
             and {nseam} cross a seam"
        )
    })
}

/// The graphics box `testgridgap.c` gives a whole-sky image, 800 by 400
/// pixels: 0.1 to 0.9 across and, in single precision from a double
/// product, 0.3 to 0.7 up; `testgrid.c`'s box, whose delta is computed in
/// single precision, differs in the last bit.
#[test]
fn the_graphics_box_is_the_c_programs() {
    assert_eq!(
        testgridgap_gbox([0.5, 0.5, 800.5, 400.5]),
        [0.1, 0.3f32, 0.9, 0.7f32]
    );
    assert_eq!(
        testgridgap_gbox([0.5, 0.5, 400.5, 800.5]),
        [0.3f32, 0.1, 0.7f32, 0.9]
    );
}

#[test]
fn no_grid_line_crosses_a_gap_in_the_sky() {
    let failures: Vec<String> = CASES
        .iter()
        .filter_map(|&(head, system)| check_grid(head, system))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

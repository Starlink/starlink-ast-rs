// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Probe the FrameSet a FITS header reads as, for comparing platforms.
//!
//! Usage:
//!
//! ```text
//! cargo run -p starlink-ast --features attribute-strings --example header_probe -- \
//!     <header> "<settings>" dump
//! cargo run -p starlink-ast --features attribute-strings --example header_probe -- \
//!     <header> "<settings>" meridian <longitude-degrees> [samples]
//! cargo run -p starlink-ast --features attribute-strings --example header_probe -- \
//!     <header> "<settings>" grid "<plot-settings>"
//! ```
//!
//! `<header>` is a file of FITS cards, such as one under
//! `tests/fixtures/plot/proj`, and `<settings>` is applied to the FrameSet
//! (`System=Galactic`; an empty string for none). `dump` prints the
//! FrameSet's Native dump, whose MatrixMap elements are where a platform's
//! libm first shows. `meridian` maps a line of constant longitude, at
//! `samples` (default 181) latitudes from -90 to 90 degrees, into pixels and
//! prints the runs of equal pixel x, which shows which edge of a projection's
//! seam each stretch lands on. `grid` draws a grid as `testgrid.c` does, on
//! the 0.1 to 0.9 graphics box corrected for the image's aspect ratio, with
//! the plot settings, through a logging backend, and prints the call log,
//! or the error the drawing stops with.

use starlink_ast::AnyObject;
use starlink_ast::attributes::Attributes;
use starlink_ast::channel::Channel;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::fitschan::FitsChan;
use starlink_ast::frames::{Frame, FrameSet};
use starlink_ast::grf::LogGrf;
use starlink_ast::mappings::Mapping;
use starlink_ast::plot::{Draw, Plot};

fn usage() -> ! {
    eprintln!("usage: header_probe <header> \"<settings>\" dump");
    eprintln!("       header_probe <header> \"<settings>\" meridian <longitude> [samples]");
    eprintln!("       header_probe <header> \"<settings>\" grid \"<plot-settings>\"");
    std::process::exit(2);
}

/// The FITS header's text and the FrameSet it reads as, with `settings`.
fn read(path: &str, settings: &str) -> (String, FrameSet) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(2);
    });
    let mut fc = FitsChan::from_header(&text).expect("a FITS header");
    let object = fc.read().expect("read").expect("an object in the header");
    let AnyObject::FrameSet(mut fs) = object else {
        eprintln!("{path}: the header does not read as a FrameSet");
        std::process::exit(2);
    };
    if !settings.trim().is_empty() {
        fs.set_attributes(settings).expect("the FrameSet settings");
    }
    (text, fs)
}

/// The plot box `testgrid.c` uses for a header: its pixel grid.
fn naxis_box(text: &str) -> [f64; 4] {
    let naxis = |key: &str| {
        text.lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l[10..].split_whitespace().next()?.parse::<i32>().ok())
            .unwrap_or(100)
    };
    [
        0.5,
        0.5,
        f64::from(naxis("NAXIS1  =")) + 0.5,
        f64::from(naxis("NAXIS2  =")) + 0.5,
    ]
}

/// The graphics box `testgrid.c` uses for a plot box, in single precision.
fn testgrid_gbox(pbox: [f64; 4]) -> [f32; 4] {
    let mut gbox = [0.1f32, 0.1, 0.9, 0.9];
    let mut asp = ((pbox[3] - pbox[1]) / (pbox[2] - pbox[0])) as f32;
    if !(0.05..=20.0).contains(&asp) {
        asp = 1.0;
    }
    if asp > 1.0 {
        let delta = 0.5f32 * ((gbox[2] - gbox[0]) - (gbox[3] - gbox[1]) / asp);
        gbox[2] -= delta;
        gbox[0] += delta;
    } else {
        let delta = 0.5f32 * ((gbox[3] - gbox[1]) - asp * (gbox[2] - gbox[0]));
        gbox[3] -= delta;
        gbox[1] += delta;
    }
    gbox
}

fn meridian(fs: &FrameSet, lon: f64, samples: usize) {
    let d2r = std::f64::consts::PI / 180.0;
    let lats: Vec<f64> = (0..samples)
        .map(|k| (-90.0 + 180.0 * k as f64 / (samples as f64 - 1.0)) * d2r)
        .collect();
    let lons = vec![lon * d2r; samples];
    let (x, _) = fs.tran2(&lons, &lats, false).expect("sky to pixel");
    let mut runs: Vec<(String, usize, f64)> = Vec::new();
    for (k, &xi) in x.iter().enumerate() {
        let side = if xi == BAD_VALUE {
            "bad".to_string()
        } else {
            format!("{xi:.3}")
        };
        match runs.last_mut() {
            Some((s, n, _)) if *s == side => *n += 1,
            _ => runs.push((side, 1, lats[k] / d2r)),
        }
    }
    println!(
        "longitude {lon}: {samples} samples, {} runs of pixel x",
        runs.len()
    );
    for (side, n, from) in &runs {
        println!("  x={side} for {n} samples from latitude {from:+.2}");
    }
}

fn grid(text: &str, fs: &FrameSet, settings: &str) {
    let pbox = naxis_box(text);
    let mut plot = Plot::new(fs, testgrid_gbox(pbox), pbox).expect("a Plot");
    plot.set_title("A FITS test").expect("the title");
    plot.set_attributes(settings).expect("the plot settings");
    let mut grf = LogGrf::new(Vec::new());
    let result = plot.draw_grid(&mut grf);
    print!(
        "{}",
        String::from_utf8(grf.finish().expect("the log")).expect("UTF-8")
    );
    if let Err(e) = result {
        println!("ERROR: {e}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        usage();
    }
    let (text, fs) = read(&args[1], &args[2]);
    match args[3].as_str() {
        "dump" => print!("{}", fs.to_native_string().expect("a dump")),
        "meridian" => {
            let lon: f64 = args
                .get(4)
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(|| usage());
            let samples: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(181);
            meridian(&fs, lon, samples);
        }
        "grid" => grid(&text, &fs, args.get(4).map_or("", |s| s.as_str())),
        _ => usage(),
    }
}

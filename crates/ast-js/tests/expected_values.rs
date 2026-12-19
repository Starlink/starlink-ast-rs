// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The values the package's Node tests compare against, computed here from the
//! Rust library through the binding's plain-Rust layer.
//!
//! Each fixture has a file in `js/test/expected/` holding its input points,
//! one array per axis; those points transformed forward; each transformed
//! point formatted; the object as Native text; and the FITS-WCS cards written
//! for the object read back from that text. Every `f64` is written as the 16
//! hexadecimal digits of its bits.
//!
//! This test recomputes each file and fails when the committed one differs:
//! bit for bit for a linear fixture, and within the fixture's `ulps` for the
//! others, whose transforms call the math library. `AST_JS_REGENERATE=1`
//! rewrites the files instead.

use std::path::{Path, PathBuf};

use ast_js::fits::{cards, new_fitschan, put_card_array, read, write};
use ast_js::objects::{self, Wrapped};
use ast_js::points::{format_point, tran};
use serde_json::{Value, json};
use starlink_ast::frames::{Frame, FrameSet};
use starlink_ast::mappings::Mapping;

/// Where a fixture's object comes from.
#[derive(Clone, Copy)]
enum Source {
    /// A file of FITS header cards, one per line, read by a FitsChan.
    Header,
    /// A Native text.
    Native,
}

struct Fixture {
    /// The file's name in `js/test/expected/`, without `.json`.
    name: &'static str,
    /// The fixture's path from the repository root.
    path: &'static str,
    source: Source,
    /// Whether the transform is arithmetic alone, so that every platform
    /// gives the same bits.
    linear: bool,
    /// The largest difference, in units in the last place, between a forward
    /// value computed by the package under WebAssembly and the value here.
    ulps: u64,
    /// The input points, one coordinate per pixel axis.
    points: &'static [&'static [f64]],
}

const PIXELS_100: &[&[f64]] = &[
    &[1.0, 1.0],
    &[50.0, 50.0],
    &[100.0, 1.0],
    &[1.0, 100.0],
    &[100.0, 100.0],
    &[33.25, 71.5],
    &[f64::NAN, 50.0],
];

const FIXTURES: &[Fixture] = &[
    Fixture {
        name: "pixel-shear",
        path: "crates/starlink-ast/tests/fixtures/wcsconv/inputs/pixel-shear.head",
        source: Source::Header,
        linear: true,
        ulps: 0,
        points: PIXELS_100,
    },
    Fixture {
        name: "tan-cdmatrix",
        path: "crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-cdmatrix.head",
        source: Source::Header,
        linear: false,
        ulps: 0,
        points: PIXELS_100,
    },
    Fixture {
        name: "lsst",
        path: "crates/starlink-ast/tests/fixtures/serialisation/lsst.ast",
        source: Source::Native,
        linear: false,
        ulps: 0,
        points: &[
            &[0.0, 0.0],
            &[2000.0, 2000.0],
            &[4000.0, 0.0],
            &[0.0, 4000.0],
            &[4000.0, 4000.0],
            &[1234.5, 3210.25],
            &[f64::NAN, 100.0],
        ],
    },
    Fixture {
        name: "ifu",
        path: "crates/starlink-ast/tests/fixtures/ifu.head",
        source: Source::Header,
        linear: false,
        ulps: 0,
        points: &[
            &[1.0, 1.0],
            &[20.5, 10.5],
            &[40.0, 1.0],
            &[1.0, 20.0],
            &[40.0, 20.0],
            &[12.25, 7.75],
            &[20.5, f64::NAN],
        ],
    },
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

fn unhex(value: &Value) -> f64 {
    let text = value.as_str().expect("a hexadecimal string");
    f64::from_bits(u64::from_str_radix(text, 16).expect("16 hexadecimal digits"))
}

/// The FrameSet a fixture describes.
fn object(fixture: &Fixture) -> FrameSet {
    let text = std::fs::read_to_string(repo_root().join(fixture.path)).unwrap();
    let wrapped = match fixture.source {
        Source::Header => {
            let mut chan = new_fitschan("").unwrap();
            let lines: Vec<String> = text.lines().map(str::to_string).collect();
            put_card_array(&mut chan, &lines).unwrap();
            read(&mut chan)
                .unwrap()
                .expect("the header describes an object")
        }
        Source::Native => objects::from_native(&text).unwrap(),
    };
    match wrapped {
        Wrapped::FrameSet(frameset) => *frameset,
        other => panic!("{}: expected a FrameSet, read {other:?}", fixture.path),
    }
}

/// The file's contents, computed from the library.
fn expected(fixture: &Fixture) -> Value {
    let frameset = object(fixture);
    let mapping: &dyn Mapping = &frameset;
    let frame: &dyn Frame = &frameset;
    let (nin, nout) = (mapping.nin(), mapping.nout());
    let npoint = fixture.points.len();
    let inputs: Vec<Vec<f64>> = (0..nin)
        .map(|axis| fixture.points.iter().map(|p| p[axis]).collect())
        .collect();
    let mut outputs = vec![vec![0.0; npoint]; nout];
    {
        let ins: Vec<&[f64]> = inputs.iter().map(Vec::as_slice).collect();
        let mut outs: Vec<&mut [f64]> = outputs.iter_mut().map(Vec::as_mut_slice).collect();
        tran(mapping, &ins, true, &mut outs).unwrap();
    }
    let formatted: Vec<Vec<String>> = (0..npoint)
        .map(|i| {
            let point: Vec<f64> = outputs.iter().map(|axis| axis[i]).collect();
            format_point(frame, &point).unwrap()
        })
        .collect();
    let any = objects::frame_to_any(&frameset).unwrap();
    let native = objects::to_native(&any, None, None).unwrap();
    let reread = objects::from_native(&native).unwrap();
    let reread = match reread {
        Wrapped::FrameSet(frameset) => objects::frame_to_any(frameset.as_ref()).unwrap(),
        other => panic!("{}: Native text read back as {other:?}", fixture.path),
    };
    let mut chan = new_fitschan("Encoding=FITS-WCS").unwrap();
    write(&mut chan, &reread).unwrap();
    let fits = cards(&mut chan).unwrap();
    let hexes = |axes: &[Vec<f64>]| -> Vec<Vec<String>> {
        axes.iter()
            .map(|axis| axis.iter().copied().map(hex).collect())
            .collect()
    };
    json!({
        "fixture": fixture.path,
        "linear": fixture.linear,
        "ulps": fixture.ulps,
        "points": { "in": hexes(&inputs), "forward": hexes(&outputs) },
        "formatted": formatted,
        "native": native,
        "fits": fits,
    })
}

/// The distance between `a` and `b` in units in the last place, counting
/// across zero; `None` when exactly one of them is NaN, and 0 when both are.
fn ulps_between(a: f64, b: f64) -> Option<u64> {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => return Some(0),
        (false, false) => {}
        _ => return None,
    }
    // The bits as an integer that orders the values, -0 one below +0.
    let ordered = |x: f64| {
        let bits = x.to_bits();
        let magnitude = (bits & !(1 << 63)) as i64;
        if bits >> 63 == 1 {
            -magnitude - 1
        } else {
            magnitude
        }
    };
    Some(ordered(a).abs_diff(ordered(b)))
}

/// The differences between `committed` and `computed`, a forward value
/// counting as one when it is more than `ulps` away.
fn differences(committed: &Value, computed: &Value, ulps: u64) -> Vec<String> {
    let mut found = Vec::new();
    for key in ["fixture", "linear", "ulps", "formatted", "native", "fits"] {
        if committed[key] != computed[key] {
            found.push(format!("{key} differs"));
        }
    }
    if committed["points"]["in"] != computed["points"]["in"] {
        found.push("points.in differs".to_string());
    }
    let (Some(old), Some(new)) = (
        committed["points"]["forward"].as_array(),
        computed["points"]["forward"].as_array(),
    ) else {
        found.push("points.forward is missing".to_string());
        return found;
    };
    if old.len() != new.len() {
        found.push(format!(
            "{} forward axes, where {} were computed",
            old.len(),
            new.len()
        ));
        return found;
    }
    for (axis, (old, new)) in old.iter().zip(new).enumerate() {
        let (old, new) = (old.as_array().unwrap(), new.as_array().unwrap());
        if old.len() != new.len() {
            found.push(format!(
                "forward axis {} has {} values",
                axis + 1,
                old.len()
            ));
            continue;
        }
        for (i, (a, b)) in old.iter().zip(new).enumerate() {
            let (a, b) = (unhex(a), unhex(b));
            match ulps_between(a, b) {
                Some(d) if d <= ulps => {}
                d => found.push(format!(
                    "forward axis {} point {}: committed {a:e}, computed {b:e} ({d:?} ulps)",
                    axis + 1,
                    i + 1
                )),
            }
        }
    }
    found
}

#[test]
fn the_committed_expected_values_are_the_librarys() {
    let regenerate = std::env::var_os("AST_JS_REGENERATE").is_some();
    let dir = repo_root().join("js/test/expected");
    let mut failures = Vec::new();
    for fixture in FIXTURES {
        assert!(
            !fixture.linear || fixture.ulps == 0,
            "{}: a linear fixture is compared bit for bit",
            fixture.name
        );
        let computed = expected(fixture);
        let path = dir.join(format!("{}.json", fixture.name));
        if regenerate {
            std::fs::create_dir_all(&dir).unwrap();
            let text = serde_json::to_string_pretty(&computed).unwrap() + "\n";
            std::fs::write(&path, text).unwrap();
            continue;
        }
        let committed: Value = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap(),
            Err(e) => {
                failures.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        for difference in differences(&committed, &computed, fixture.ulps) {
            failures.push(format!("{}: {difference}", fixture.name));
        }
    }
    assert!(
        failures.is_empty(),
        "the expected values differ from the library's (AST_JS_REGENERATE=1 rewrites them):\n  {}",
        failures.join("\n  ")
    );
}

#[test]
fn ulps_count_across_zero_and_nan_matches_only_nan() {
    assert_eq!(ulps_between(1.0, 1.0), Some(0));
    assert_eq!(
        ulps_between(1.0, f64::from_bits(1.0f64.to_bits() + 3)),
        Some(3)
    );
    assert_eq!(ulps_between(0.0, -0.0), Some(1));
    assert_eq!(ulps_between(f64::from_bits(1), -f64::from_bits(1)), Some(3));
    assert_eq!(ulps_between(f64::NAN, -f64::NAN), Some(0));
    assert_eq!(ulps_between(f64::NAN, 1.0), None);
}

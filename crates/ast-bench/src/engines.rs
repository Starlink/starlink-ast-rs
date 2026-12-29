// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The same transforms on every engine: the port's two paths, the C library,
//! and, through `js/bench/engines.mjs`, the npm package.
//!
//! The cases of `engines.txt` are whole images and single Mappings. The
//! points are a square grid, as in the C library's `perf/bench_frameset.c`,
//! and both programs make it with the same arithmetic. Each times one call of
//! a batch and prints a line for it, so that `tools/perf/compare_engines.py`
//! can run the two in turn and put their times side by side. The C library is
//! built as people build it, with its own options for a release.

use std::path::Path;
use std::time::Instant;

use starlink_ast::AnyObject;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::{Points, PointsMut};
use starlink_ast::frames::FrameRef;
use starlink_ast::mappings::{DynMapping, Mapping};

use crate::load::{Loaded, load_fixture};
use crate::run::Engines;

/// The cases, relative to this crate.
pub const CASES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/engines.txt");

/// The directory the cases' files are relative to.
const CRATES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

/// The shortest a timed batch may be, in seconds, as in `bench_frameset`.
const MIN_BATCH: f64 = 0.01;

/// The side of the grid whose results [`write_values`] writes.
pub const VALUES_SIDE: usize = 256;

/// One line of the case list.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineCase {
    /// Its name in the output.
    pub name: String,
    /// Whether it is an image, whose simplified Mapping from pixels to sky is
    /// timed, and not a Mapping timed as it is read.
    pub image: bool,
    /// The file, relative to `crates/`.
    pub file: String,
    /// The range of each input axis.
    pub ranges: Vec<(f64, f64)>,
    /// Whether the ranges are those of the forward transformation's inputs.
    pub forward: bool,
}

/// Parse a case list, whose format its own header gives.
pub fn parse_cases(text: &str) -> Result<Vec<EngineCase>, String> {
    let parse = |line: &str| -> Option<EngineCase> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [name, kind, file, ranges, way] = fields[..] else {
            return None;
        };
        let ranges = ranges
            .split(',')
            .map(|r| {
                let (lo, hi) = r.split_once(':')?;
                Some((lo.parse().ok()?, hi.parse().ok()?))
            })
            .collect::<Option<Vec<(f64, f64)>>>()?;
        Some(EngineCase {
            name: name.to_string(),
            image: match kind {
                "image" => true,
                "mapping" => false,
                _ => return None,
            },
            file: file.to_string(),
            ranges,
            forward: match way {
                "forward" => true,
                "inverse" => false,
                _ => return None,
            },
        })
    };
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| parse(l).ok_or_else(|| format!("cannot read the case {l:?}")))
        .collect()
}

/// The cases of [`CASES`] whose names are in `only`, or all if it is empty.
pub fn cases(only: &[&str]) -> Result<Vec<EngineCase>, String> {
    let text = std::fs::read_to_string(CASES).map_err(|e| format!("{CASES}: {e}"))?;
    let all = parse_cases(&text)?;
    if let Some(name) = only.iter().find(|n| all.iter().all(|c| c.name != **n)) {
        return Err(format!("no case is called {name:?}"));
    }
    Ok(all
        .into_iter()
        .filter(|c| only.is_empty() || only.contains(&c.name.as_str()))
        .collect())
}

/// A grid of `side` by `side` points over the first two of `ranges`, the
/// first varying fastest, with any other axis at the middle of its range; one
/// axis after another.
pub fn grid(ranges: &[(f64, f64)], side: usize) -> Vec<f64> {
    let n = side * side;
    let mut out = Vec::with_capacity(ranges.len() * n);
    for (j, &(lo, hi)) in ranges.iter().enumerate() {
        out.extend((0..n).map(|i| {
            let along = match j {
                0 => (i % side) as f64 + 0.5,
                1 => (i / side) as f64 + 0.5,
                _ => 0.5 * side as f64,
            };
            lo + (hi - lo) * along / side as f64
        }));
    }
    out
}

/// The points of `columns`, which holds `naxes` axes one after another, that
/// have a value on every axis.
pub fn good_points(columns: &[f64], naxes: usize) -> Vec<f64> {
    let n = columns.len() / naxes;
    let good: Vec<usize> = (0..n)
        .filter(|i| {
            (0..naxes).all(|j| {
                let v = columns[j * n + i];
                v.is_finite() && v != BAD_VALUE
            })
        })
        .collect();
    (0..naxes)
        .flat_map(|j| good.iter().map(move |i| columns[j * n + i]))
        .collect()
}

/// One batch's time.
#[derive(Clone, Debug)]
pub struct Timing {
    /// The case's name.
    pub case: String,
    /// "forward", "inverse", or "load": reading the file and making the
    /// Mapping.
    pub dir: &'static str,
    /// The points in a call.
    pub n: usize,
    /// "rust", "rust-nan" or "c".
    pub engine: &'static str,
    /// Seconds per call.
    pub seconds: f64,
}

impl std::fmt::Display for Timing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}\t{}\t{}\t{}\t{:e}",
            self.case, self.dir, self.n, self.engine, self.seconds
        )
    }
}

fn load_rust(case: &EngineCase) -> Result<DynMapping, String> {
    let fail = |e: starlink_ast::error::AstError| format!("{}: {e}", case.name);
    let obj: Box<AnyObject> = match load_fixture(Path::new(CRATES), &case.file)? {
        Loaded::Mapping(obj) => obj,
        Loaded::Untransformable(why) => return Err(format!("{}: {why}", case.name)),
    };
    match (case.image, &*obj) {
        (true, AnyObject::FrameSet(fs)) => fs
            .mapping(FrameRef::Base, FrameRef::Current)
            .and_then(|m| m.simplify())
            .map_err(fail),
        (true, _) => Err(format!("{}: not a FrameSet", case.name)),
        (false, _) => Ok(obj.as_mapping().expect("loaded as a Mapping").clone_box()),
    }
}

#[cfg(feature = "c-oracle")]
fn load_c<'a>(
    engine: &'a crate::c_engine::CEngine,
    case: &EngineCase,
) -> Result<crate::c_engine::CMapping<'a>, String> {
    let map = engine.load(Path::new(CRATES), &case.file)?;
    if case.image { map.simplify() } else { Ok(map) }
}

type Call<'a> = Box<dyn FnMut(&[f64], &mut [f64]) -> Result<(), String> + 'a>;

/// An operation to time, and the engine that does it.
type NamedOp<'a> = (&'static str, Box<dyn FnMut() -> Result<(), String> + 'a>);

/// The calls that transform `n` points in one direction, by engine.
fn calls<'a>(
    map: &'a dyn Mapping,
    #[cfg(feature = "c-oracle")] c_map: Option<&'a crate::c_engine::CMapping<'_>>,
    engines: Engines,
    forward: bool,
    n: usize,
) -> Vec<(&'static str, Call<'a>)> {
    let mut out: Vec<(&'static str, Call<'a>)> = Vec::new();
    if engines != Engines::C {
        for nan in [false, true] {
            let call = move |input: &[f64], output: &mut [f64]| -> Result<(), String> {
                let fail = |e: starlink_ast::error::AstError| e.to_string();
                let input = Points::new(input.chunks_exact(n)).map_err(fail)?;
                let output = PointsMut::new(output.chunks_exact_mut(n)).map_err(fail)?;
                if nan {
                    map.transform_into_nan(input, forward, output)
                } else {
                    map.transform_into(input, forward, output)
                }
                .map_err(fail)
            };
            out.push((if nan { "rust-nan" } else { "rust" }, Box::new(call)));
        }
    }
    #[cfg(feature = "c-oracle")]
    if let Some(c_map) = c_map {
        out.push((
            "c",
            Box::new(move |input, output| {
                c_map.tran(forward, n, input.len() / n, input, output.len() / n, output)
            }),
        ));
    }
    out
}

/// Time batches of `op`, doubling the calls in a batch until it takes at
/// least [`MIN_BATCH`]; the calls in a batch.
fn batch_size(op: &mut dyn FnMut() -> Result<(), String>) -> Result<usize, String> {
    let mut ncall = 1;
    while time_batch(ncall, op)? < MIN_BATCH && ncall < 1 << 20 {
        ncall *= 2;
    }
    Ok(ncall)
}

fn time_batch(ncall: usize, op: &mut dyn FnMut() -> Result<(), String>) -> Result<f64, String> {
    let start = Instant::now();
    for _ in 0..ncall {
        op()?;
    }
    Ok(start.elapsed().as_secs_f64())
}

/// Time `ops` in turn, `reps` times each, and report the seconds per call.
fn time_ops(
    case: &str,
    dir: &'static str,
    n: usize,
    reps: usize,
    ops: &mut [NamedOp<'_>],
    report: &mut dyn FnMut(&Timing),
) -> Result<(), String> {
    let fail = |e: String| format!("{case} {dir} N={n}: {e}");
    let mut ncalls = Vec::new();
    for (_, op) in ops.iter_mut() {
        ncalls.push(batch_size(op).map_err(fail)?);
    }
    for _ in 0..reps {
        for ((engine, op), &ncall) in ops.iter_mut().zip(&ncalls) {
            let seconds = time_batch(ncall, op).map_err(fail)? / ncall as f64;
            report(&Timing {
                case: case.to_string(),
                dir,
                n,
                engine,
                seconds,
            });
        }
    }
    Ok(())
}

/// Time `cases` on `engines` for grids with each of `sides`, `reps` times,
/// calling `report` with each time as it is taken. For an image, the time to
/// read it and simplify its Mapping is reported too.
pub fn run(
    cases: &[EngineCase],
    engines: Engines,
    sides: &[usize],
    reps: usize,
    report: &mut dyn FnMut(&Timing),
) -> Result<(), String> {
    #[cfg(feature = "c-oracle")]
    let c_engine = open_c(engines)?;
    #[cfg(not(feature = "c-oracle"))]
    if engines != Engines::Rust {
        return Err("timing C needs ast-bench's c-oracle feature".into());
    }
    for case in cases {
        let map = load_rust(case)?;
        #[cfg(feature = "c-oracle")]
        let c_map = c_engine.as_ref().map(|e| load_c(e, case)).transpose()?;
        if case.image {
            let mut ops: Vec<NamedOp<'_>> = Vec::new();
            if engines != Engines::C {
                ops.push(("rust", Box::new(|| load_rust(case).map(drop))));
            }
            #[cfg(feature = "c-oracle")]
            if let Some(e) = &c_engine {
                ops.push(("c", Box::new(|| load_c(e, case).map(drop))));
            }
            time_ops(&case.name, "load", 1, reps, &mut ops, report)?;
        }
        for &side in sides {
            let mut input = grid(&case.ranges, side);
            for forward in [case.forward, !case.forward] {
                let (nin, nout) = dims(&*map, forward);
                if input.len() < nin {
                    return Err(format!("{}: no point to transform", case.name));
                }
                let n = input.len() / nin;
                let mut output = vec![0.0; nout * n];
                let mut named = calls(
                    &*map,
                    #[cfg(feature = "c-oracle")]
                    c_map.as_ref(),
                    engines,
                    forward,
                    n,
                );
                {
                    let cell = std::cell::RefCell::new(&mut output);
                    let (input, cell) = (&input, &cell);
                    let mut ops: Vec<NamedOp<'_>> = Vec::new();
                    for (engine, call) in &mut named {
                        ops.push((
                            engine,
                            Box::new(move || call(input, &mut cell.borrow_mut())),
                        ));
                    }
                    let dir = if forward { "forward" } else { "inverse" };
                    time_ops(&case.name, dir, n, reps, &mut ops, report)?;
                }
                drop(input);
                // C leaves AST__BAD and the NaN path NaN; neither is a point.
                input = good_points(&output, nout);
            }
        }
    }
    Ok(())
}

fn dims(map: &dyn Mapping, forward: bool) -> (usize, usize) {
    if forward {
        (map.nin(), map.nout())
    } else {
        (map.nout(), map.nin())
    }
}

#[cfg(feature = "c-oracle")]
fn open_c(engines: Engines) -> Result<Option<crate::c_engine::CEngine>, String> {
    match engines {
        Engines::Rust => Ok(None),
        _ => crate::c_engine::CEngine::open(crate::c_engine::Variant::Release).map(Some),
    }
}

/// Write each engine's results for a grid of [`VALUES_SIDE`] into `dir`, one
/// file of little-endian doubles per case, direction and engine, named
/// `<case>-<direction>-<engine>.f64`. The second direction's inputs are the
/// port's results of the first, without the points that have none, for every
/// engine.
pub fn write_values(cases: &[EngineCase], engines: Engines, dir: &Path) -> Result<(), String> {
    #[cfg(feature = "c-oracle")]
    let c_engine = open_c(engines)?;
    for case in cases {
        let map = load_rust(case)?;
        #[cfg(feature = "c-oracle")]
        let c_map = c_engine.as_ref().map(|e| load_c(e, case)).transpose()?;
        let mut input = grid(&case.ranges, VALUES_SIDE);
        for forward in [case.forward, !case.forward] {
            let (nin, nout) = dims(&*map, forward);
            let n = input.len() / nin;
            let mut next = Vec::new();
            for (engine, mut call) in calls(
                &*map,
                #[cfg(feature = "c-oracle")]
                c_map.as_ref(),
                engines,
                forward,
                n,
            ) {
                let mut output = vec![0.0; nout * n];
                call(&input, &mut output).map_err(|e| format!("{}: {e}", case.name))?;
                let way = if forward { "forward" } else { "inverse" };
                let path = dir.join(format!("{}-{way}-{engine}.f64", case.name));
                let bytes: Vec<u8> = output.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                if engine == "rust" {
                    next = good_points(&output, nout);
                }
            }
            input = next;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_line_parses() {
        let c = parse_cases("# note\n\na image x/y.head 0.5:4.5,-1:1 inverse\n").unwrap();
        assert_eq!(
            c,
            [EngineCase {
                name: "a".into(),
                image: true,
                file: "x/y.head".into(),
                ranges: vec![(0.5, 4.5), (-1.0, 1.0)],
                forward: false,
            }]
        );
        for bad in [
            "a image x",
            "a what x 0:1 forward",
            "a image x 0-1 forward",
            "a image x 0:1 back",
        ] {
            assert!(parse_cases(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_grid_is_of_pixel_centers_when_there_is_one_per_pixel() {
        assert_eq!(
            grid(&[(0.5, 2.5), (0.5, 2.5), (0.0, 10.0)], 2),
            [1.0, 2.0, 1.0, 2.0, 1.0, 1.0, 2.0, 2.0, 5.0, 5.0, 5.0, 5.0]
        );
    }

    #[test]
    fn points_without_a_value_are_dropped() {
        let v = [1.0, BAD_VALUE, 3.0, 4.0, 5.0, 6.0, f64::NAN, 8.0];
        assert_eq!(good_points(&v, 2), [1.0, 4.0, 5.0, 8.0]);
    }

    #[test]
    fn every_case_transforms_and_returns_on_both_paths() {
        let cases = cases(&[]).unwrap();
        let mut seen = Vec::new();
        run(&cases, Engines::Rust, &[2], 1, &mut |t| {
            assert!(t.seconds > 0.0, "{t}");
            seen.push((t.case.clone(), t.dir, t.engine));
        })
        .unwrap();
        for c in &cases {
            for dir in ["forward", "inverse"] {
                for engine in ["rust", "rust-nan"] {
                    assert!(
                        seen.contains(&(c.name.clone(), dir, engine)),
                        "{} {dir} {engine}",
                        c.name
                    );
                }
            }
        }
    }
}

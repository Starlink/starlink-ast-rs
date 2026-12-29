// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Threads that use the library for the first time at the same moment.
//!
//! The C ancestor is `ast_tester/testclassinit.c`, whose threads race to set
//! up the static variables of each class. Here the tables made on first use
//! (the units and their definitions, the constants of a MathMap, the YAML
//! directives) are each made by one thread while the others wait, which rules
//! out a race but not two threads that wait for each other, nor a result that
//! depends on which thread made a table.
//!
//! A table is made once in a process and the other tests of this program use
//! them too, so the threads run in a child process that does nothing else.
//! Beside the work of the C test, they convert units and write YAML, which
//! use those tables.
//!
//! C's threads meet once, before they start. Some tables here are made in
//! microseconds, less than the threads drift apart by then, so they meet
//! before each step as well. In other processes each starts at a different
//! part of the work, so that they come to the tables in different orders,
//! which two threads must do to wait for each other.

use std::collections::BTreeMap;
use std::process::Command;
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::Duration;

use starlink_ast::attributes::Attributes;
use starlink_ast::channel::YamlEncoding;
use starlink_ast::coords::PointSet;
use starlink_ast::frames::{
    BasicFrame, BasicFrameBuilder, CmpFrame, DSBSpecFrame, FluxFrame, SkyFrame, SkySystem,
    SpecFluxFrame, SpecFrame, SpecSystem, TimeFrame, TimeSystem,
};
use starlink_ast::mappings::*;
use starlink_ast::prelude::*;
use starlink_ast::regions::{
    BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, EllipseBuilder,
    IntervalBuilder, NullRegionBuilder, PolygonBuilder,
};
use starlink_ast::{AnyObject, Channel, FitsChan, KeyMap, YamlChan, from_native_string};

/// The variable that tells a copy of this test program that it is the child,
/// and the order its threads work in.
const CHILD: &str = "AST_TEST_CLASSINIT_CHILD";

/// Every thread does the same work in the same order, and they wait for each
/// other before each step.
const TOGETHER: &str = "together";

/// Each thread starts at a different part of the work.
const APART: &str = "apart";

const NTHREAD: usize = 8;

/// Whether the threads meet at a table depends on timing, so they are given
/// several chances in each order, as many as C's continuous integration gives
/// them.
const NPROCESS: usize = 5;

/// A thread that has given no results after this long waits for ever. It is
/// far longer than the work takes.
const TIMEOUT: Duration = Duration::from_secs(120);

/// The values a step gave, as bits, or text.
type Values = Vec<String>;

struct Results {
    /// What each step gave, by its name.
    values: BTreeMap<String, Values>,
    /// Where the threads wait for each other after each step, if they do.
    gate: Option<Arc<Barrier>>,
}

impl Results {
    fn store(&mut self, name: &str, value: impl std::fmt::Debug) {
        let values = self.values.entry(name.to_string()).or_default();
        values.push(format!("{value:?}"));
    }

    fn end_step(&self) {
        if let Some(gate) = &self.gate {
            gate.wait();
        }
    }

    fn store_bits(&mut self, name: &str, values: &[f64]) {
        let bits: Vec<u64> = values.iter().map(|v| v.to_bits()).collect();
        self.store(name, bits);
    }

    /// Simplify a 2-D Mapping and transform three positions with it, in the
    /// directions that are defined.
    fn use_mapping(&mut self, name: &str, map: &dyn Mapping) {
        let points = PointSet::from_columns(&[&[0.3, 0.5, 0.7], &[0.2, 0.4, 0.6]]).unwrap();
        let map = map.simplify().unwrap();
        for (forward, defined) in [(false, map.has_inverse()), (true, map.has_forward())] {
            if defined {
                let out = map.transform(&points, forward).unwrap();
                for i in 0..points.npoint() {
                    self.store_bits(name, &out.point(i));
                }
            }
        }
        self.end_step();
    }

    /// The distance between two positions in a 2-D Frame, and its title.
    fn use_frame(&mut self, name: &str, frame: &dyn Frame) {
        let distance = frame.distance(&[0.1, 0.2], &[0.3, 0.5]).unwrap();
        self.store_bits(name, &[distance]);
        self.store(name, frame.title().unwrap());
        self.end_step();
    }
}

fn frame(naxes: usize) -> BasicFrame {
    BasicFrameBuilder::new(naxes).build().unwrap()
}

fn term(coeff: f64, out_axis: usize, powers: [usize; 2]) -> PolyTerm {
    PolyTerm {
        coeff,
        out_axis,
        powers: powers.to_vec(),
    }
}

fn use_mappings(r: &mut Results) {
    let shift = [1.0, 2.0];
    let poly = [term(1.0, 1, [1, 0]), term(2.0, 2, [0, 1])];
    let series = |a: DynMapping, b: DynMapping| CmpMap::new(a, b, Composition::Series).unwrap();
    let parallel = |a: DynMapping, b: DynMapping| CmpMap::new(a, b, Composition::Parallel).unwrap();

    r.use_mapping("UnitMap", &UnitMap::new(2).unwrap());
    r.use_mapping("ZoomMap", &ZoomMap::new(2, 1.5).unwrap());
    r.use_mapping("ShiftMap", &ShiftMap::new(shift).unwrap());
    let win = WinMap::from_corners(&[0.0, 0.0], &[1.0, 1.0], &shift, &[3.0, 5.0]);
    r.use_mapping("WinMap", &win.unwrap());
    let matrix = MatrixMap::new(ndarray::array![[1.0, 0.5], [-0.5, 1.0]]);
    r.use_mapping("MatrixMap", &matrix.unwrap());
    let perm = PermMap::new(&[2, 1], &[2, 1], &[]);
    r.use_mapping("PermMap", &perm.unwrap());
    r.use_mapping("PolyMap", &PolyMap::new(2, 2, &poly, None).unwrap());
    let (lbnd, ubnd) = ([-1.0, -1.0], [1.0, 1.0]);
    let cheby = ChebyMap::new(2, 2, &poly, None, &lbnd, &ubnd, None, None);
    r.use_mapping("ChebyMap", &cheby.unwrap());
    r.use_mapping("PcdMap", &PcdMap::new(0.1, [0.0, 0.0]));
    let tan = WcsMap::new(2, WcsProjection::Tan, 1, 2);
    r.use_mapping("WcsMap", &tan.unwrap());
    let math = MathMap::new(2, 2, &["u=asinh(x)", "v=y*y"], &["x=sinh(u)", "y=sqrt(v)"]);
    r.use_mapping("MathMap", &math.unwrap());
    r.use_mapping("SlaMap", &SlaMap::new());
    let lut = LutMap::new(&[0.0, 1.0, 4.0], 0.0, 1.0).unwrap();
    let tables = parallel(Box::new(lut), Box::new(SpecMap::new()));
    r.use_mapping("LutMap and SpecMap", &tables);
    let norm = NormMap::new(Box::new(frame(2)));
    let tran = TranMap::new(Box::new(ZoomMap::new(2, 2.0).unwrap()), Box::new(norm));
    r.use_mapping("TranMap", &tran.unwrap());
    let rate = RateMap::new(Box::new(ZoomMap::new(1, 3.0).unwrap()), 1, 1).unwrap();
    let rates = parallel(Box::new(TimeMap::new()), Box::new(rate));
    r.use_mapping("TimeMap and RateMap", &rates);
    let merged = series(
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(ShiftMap::new(shift).unwrap()),
    );
    r.use_mapping("CmpMap", &merged);
}

fn use_frames(r: &mut Results) {
    let spec = || SpecFrame::new(SpecSystem::Freq);
    let flux = FluxFrame::unset_system;
    r.use_frame("Frame", &frame(2));
    r.use_frame("SkyFrame", &SkyFrame::new(SkySystem::Galactic));
    let time = TimeFrame::new(TimeSystem::Mjd);
    let cmp = CmpFrame::new(Box::new(spec()), Box::new(time));
    r.use_frame("SpecFrame and TimeFrame", &cmp.unwrap());
    let dsb = DSBSpecFrame::new(SpecSystem::Freq);
    let cmp = CmpFrame::new(Box::new(dsb), Box::new(flux()));
    r.use_frame("DSBSpecFrame and FluxFrame", &cmp.unwrap());
    r.use_frame("SpecFluxFrame", &SpecFluxFrame::new(spec(), flux()));
}

fn use_units(r: &mut Results) {
    for (from, to) in [
        ("J", "erg"),
        ("mJy", "W/m**2/Hz"),
        ("km/s", "m/s"),
        ("log(Hz)", "GHz"),
    ] {
        let with_unit = |unit: &str| {
            let mut f = frame(1);
            f.set_unit(1, unit).unwrap();
            f.set_active_unit(true);
            f
        };
        let map = with_unit(from).convert_to(&mut with_unit(to), &[]).unwrap();
        let points = PointSet::from_columns(&[&[0.5, 2.0]]).unwrap();
        let out = map.unwrap().transform(&points, true).unwrap();
        r.store_bits(&format!("{from} to {to}"), &out.axis(0)[..2]);
        r.end_step();
    }
}

fn use_regions(r: &mut Results) {
    let centre = || vec![0.4, 0.4];
    let corner = || vec![0.6, 0.5];
    let new_box = || {
        BoxRegionBuilder::new(frame(2), centre(), corner())
            .unwrap()
            .build()
            .unwrap()
    };
    let circle = CircleBuilder::new(frame(2), centre())
        .unwrap()
        .radius(0.25)
        .build()
        .unwrap();
    r.store("overlap", new_box().overlap(&circle).unwrap());
    let cmp = CmpRegionBuilder::new(new_box(), circle, CmpOperator::And).unwrap();
    r.use_mapping("CmpRegion", &cmp.build().unwrap());
    let ellipse = EllipseBuilder::new(frame(2), centre(), [0.3, 0.2], 0.2).unwrap();
    r.use_mapping("Ellipse", &ellipse.build().unwrap());
    let vertices = vec![vec![0.1, 0.2], vec![0.8, 0.2], vec![0.4, 0.9]];
    let polygon = PolygonBuilder::new(frame(2), vertices).unwrap();
    r.use_mapping("Polygon", &polygon.build().unwrap());
    let interval = IntervalBuilder::new(frame(2), centre(), corner()).unwrap();
    r.use_mapping("Interval", &interval.build().unwrap());
    let null = NullRegionBuilder::new(frame(2)).build().unwrap();
    r.use_mapping("NullRegion", &null);
}

/// Read a WCS from a FITS header, write it out in other forms, and convert it
/// to another coordinate system.
fn use_channels(r: &mut Results) {
    let mut fits = FitsChan::new().unwrap();
    for card in [
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CRVAL1  =                 10.0",
        "CRVAL2  =                 20.0",
        "CRPIX1  =                  1.0",
        "CRPIX2  =                  1.0",
        "CDELT1  =                -0.01",
        "CDELT2  =                 0.01",
    ] {
        fits.put_fits(card, false).unwrap();
    }
    fits.clear_card().unwrap();
    let wcs = fits.read().unwrap().expect("the header has a WCS");
    let text = wcs.to_native_string().unwrap();
    r.store("Native", &text);
    let copy = from_native_string(&text).unwrap();
    let mut map = KeyMap::new();
    map.put_0a("WCS", copy.clone(), None).unwrap();
    r.store("KeyMap", map.to_native_string().unwrap());
    for encoding in [YamlEncoding::Asdf, YamlEncoding::Native] {
        let mut chan = YamlChan::with_string_sink();
        chan.set_yaml_encoding(encoding);
        chan.write(&wcs).unwrap();
        r.store("YAML", chan.into_string());
        r.end_step();
    }
    let AnyObject::FrameSet(mut wcs) = copy else {
        panic!("the header is not read as a FrameSet");
    };
    r.use_mapping("FrameSet", &wcs);
    let galactic = wcs.convert_to(&mut SkyFrame::new(SkySystem::Galactic), &[]);
    r.use_mapping("to Galactic", &galactic.unwrap().unwrap());
    wcs.set_attributes("System=FK4").unwrap();
    r.use_mapping("FK4", &wcs);
}

/// Resample an image with each of the interpolation kernels that C computes
/// constants for.
fn use_kernels(r: &mut Results) {
    const NPIX: usize = 12;
    let map = ShiftMap::new([0.3]).unwrap();
    let data: [f64; NPIX] = std::array::from_fn(|i| (i * i % 7) as f64);
    let grid: (&[i64], &[i64]) = (&[1], &[NPIX as i64]);
    for interp in [
        Interp::Sinc,
        Interp::SincCos,
        Interp::SincGauss,
        Interp::SincSinc,
        Interp::Somb,
        Interp::SombCos,
    ] {
        let mut out = [0.0; NPIX];
        let input = ResampleInput {
            lbnd: grid.0,
            ubnd: grid.1,
            data: &data,
            var: None,
        };
        let mut output = ResampleOutput {
            lbnd: grid.0,
            ubnd: grid.1,
            region_lbnd: grid.0,
            region_ubnd: grid.1,
            data: &mut out,
            var: None,
        };
        let options = ResampleOptions {
            interp,
            params: &[2.0, 2.0],
            flags: ResampleFlags::default(),
            tol: 0.0,
            maxpix: 100,
        };
        let bad = starlink_ast::constants::BAD_VALUE;
        resample(&map, &input, &mut output, &options, bad).unwrap();
        r.store_bits("resample", &out);
    }
}

/// The work, from its part `first` on and then the parts before that.
///
/// The order does not change the results: only a conversion to or from AZEL
/// depends on those the thread made before, through the sidereal times it
/// keeps, and there is none here.
fn work(first: usize, gate: Option<Arc<Barrier>>) -> BTreeMap<String, Values> {
    let mut parts = [
        use_kernels,
        use_mappings,
        use_frames,
        use_units,
        use_regions,
        use_channels,
    ];
    let nparts = parts.len();
    parts.rotate_left(first % nparts);
    let mut r = Results {
        values: BTreeMap::new(),
        gate,
    };
    for part in parts {
        part(&mut r);
    }
    r.values
}

/// The threads work as soon as all are running, and this thread, which has
/// used no class until they finish, then does the same work alone.
fn threads_get_the_results_of_one(order: &str) {
    // A thread that panics would leave the others waiting for it.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(1);
    }));

    let start = Arc::new(Barrier::new(NTHREAD));
    let (tx, rx) = mpsc::channel();
    for i in 0..NTHREAD {
        let (tx, start) = (tx.clone(), Arc::clone(&start));
        let (first, gate) = match order {
            TOGETHER => (0, Some(Arc::clone(&start))),
            APART => (i, None),
            _ => panic!("unknown order {order}"),
        };
        thread::spawn(move || {
            start.wait();
            tx.send(work(first, gate)).unwrap();
        });
    }
    let got: Vec<_> = (0..NTHREAD)
        .map(|_| rx.recv_timeout(TIMEOUT).expect("a thread waits for ever"))
        .collect();
    let want = work(0, None);
    for got in got {
        assert!(got.keys().eq(want.keys()));
        for (step, want) in &want {
            assert_eq!(&got[step], want, "{step}");
        }
    }
}

/// Run this test in child processes whose threads work in the given order.
fn check(name: &str, order: &str) {
    if let Ok(order) = std::env::var(CHILD) {
        return threads_get_the_results_of_one(&order);
    }
    for _ in 0..NPROCESS {
        let out = Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, order)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn threads_can_use_each_class_first_at_the_same_moment() {
    let name = "test_classinit::threads_can_use_each_class_first_at_the_same_moment";
    check(name, TOGETHER);
}

#[test]
fn threads_can_use_the_classes_first_in_different_orders() {
    let name = "test_classinit::threads_can_use_the_classes_first_in_different_orders";
    check(name, APART);
}

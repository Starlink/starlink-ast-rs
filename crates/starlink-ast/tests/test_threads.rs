// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Objects used by several threads, and what a thread leaves behind.
//!
//! The C ancestor is `ast_tester/testthreadexit.c`, which checks that a
//! thread's own data is freed when the thread exits and not before the
//! Objects that refer to it. Here an Object refers to nothing of the thread
//! that made it, and the compiler rejects a program that uses one from two
//! threads at once, but neither rules out a leak or a thread that waits for
//! ever, so those are tested:
//!
//! | C check | Here |
//! |---|---|
//! | `test_exit`, `test_class_globals_freed` | `a_thread_that_exits_leaves_nothing_allocated` |
//! | `test_handoff_foreign_vtab`, `test_handoff_own_vtab` | `an_object_outlives_the_thread_that_made_it` |
//! | `test_copy` | `a_copy_outlives_the_original_and_both_their_threads` |
//! | `test_fitschan_other_thread` | `threads_alive_together_read_headers_with_dates` |
//! | `test_lock_and_annul` | `a_fitschan_dropped_by_another_thread_writes_its_cards` |
//!
//! `test_memory_cache` has no counterpart, since there is no memory cache,
//! nor has `test_lock_and_exit`, since an Object is not locked: a thread
//! that exits drops the Objects it owns.
//!
//! `test_cheby_map_cross_thread_inversion` of `ast_tester/testthreads.c` is
//! `a_chebymap_takes_its_inverse_to_another_thread`. The other checks there
//! are of C's locks and handles; that a thread cannot use an Object another
//! one owns is held by `no_class_can_be_shared_between_threads` in
//! `src/serial/object_text.rs`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::Duration;

use crate::common::native_dump;
use crate::counting_alloc::Account;
use starlink_ast::attributes::Attributes;
use starlink_ast::channel::Sink;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::frames::{BasicFrameBuilder, SkyFrame, SkySystem, SpecFrame, SpecSystem};
use starlink_ast::grf::LogGrf;
use starlink_ast::mappings::report::set_report_sink;
use starlink_ast::mappings::{ChebyMap, CmpMap, Composition, MathMap, PolyTerm, ShiftMap, ZoomMap};
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::plot3d::Plot3D;
use starlink_ast::prelude::*;
use starlink_ast::{AnyObject, FitsChan, KeyMap, from_native_string};

/// The header of `testthreadexit.c`, whose date needs a conversion to TDB.
const CARDS: [&str; 12] = [
    "NAXIS   = 2",
    "NAXIS1  = 100",
    "NAXIS2  = 100",
    "CTYPE1  = 'RA---TAN'",
    "CTYPE2  = 'DEC--TAN'",
    "CRPIX1  = 50.0",
    "CRPIX2  = 50.0",
    "CRVAL1  = 10.0",
    "CRVAL2  = 20.0",
    "CDELT1  = -0.001",
    "CDELT2  = 0.001",
    "MJD-OBS = 58849.5",
];

fn fitschan() -> FitsChan {
    let mut fc = FitsChan::new().unwrap();
    for card in CARDS {
        fc.put_fits(card, false).unwrap();
    }
    fc.clear_card().unwrap();
    fc
}

fn read_header() -> AnyObject {
    fitschan().read().unwrap().expect("the header has a WCS")
}

/// The threads of a test that waits for others give up after this long. It
/// is far longer than any of them needs, so only a thread that waits for
/// ever reaches it.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Use the classes `class_globals_freed_worker` uses in C, and every part of
/// the library that keeps something for the thread.
fn use_the_library() {
    // The local apparent sidereal times are kept for the thread.
    let mut azel = SkyFrame::new(SkySystem::Azel);
    azel.set_attributes("Epoch=2020.0").unwrap();
    let mut icrs = SkyFrame::new(SkySystem::Icrs);
    icrs.set_attributes("Epoch=2020.0").unwrap();
    let cvt = azel.convert_to(&mut icrs, &[]).unwrap().unwrap();
    let out = cvt
        .transform(&PointSet::from_rows([[0.1, 0.2]]), true)
        .unwrap();
    assert_ne!(out.point(0)[0], BAD_VALUE);

    azel.get_attribute("System").unwrap();
    azel.format(1, 0.5).unwrap();
    azel.set_attributes("ObsLon=E10:00:00").unwrap();
    azel.get_attribute("ObsLon").unwrap();
    let mut spec = SpecFrame::new(SpecSystem::Freq);
    spec.set_attributes("RefRA=10:00:00,RefDec=20:00:00,Top=5")
        .unwrap();
    spec.get_attribute("RefRA").unwrap();

    // A FrameSet restores its integrity after a change to its current Frame.
    let AnyObject::FrameSet(mut wcs) = read_header() else {
        panic!("the header is not read as a FrameSet");
    };
    wcs.set_attributes("System=Galactic").unwrap();

    let mut plot = Plot::new(&wcs, [0.0, 0.0, 1.0, 1.0], [0.5, 0.5, 100.5, 100.5]).unwrap();
    plot.draw_grid(&mut LogGrf::new(std::io::sink())).unwrap();
    let frame = BasicFrameBuilder::new(3).build().unwrap();
    let mut plot3d = Plot3D::new(
        &frame,
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
    )
    .unwrap();
    plot3d.set_attributes("Title=Test").unwrap();

    let mut keymap = KeyMap::new();
    keymap.put_0d("A", 1.5, None).unwrap();
    keymap.get_0c("A").unwrap();

    // The simplifier, the loader, a MathMap's random numbers, and a writer
    // for transformation reports that the thread never takes back.
    let series = CmpMap::new(
        Box::new(ZoomMap::new(2, 2.0).unwrap()),
        Box::new(ShiftMap::new([1.0, 2.0]).unwrap()),
        Composition::Series,
    )
    .unwrap();
    <dyn Mapping>::simplify(&series).unwrap();
    from_native_string(&native_dump(&AnyObject::FrameSet(wcs)).unwrap()).unwrap();
    let mut random = MathMap::new(1, 1, &["y=x+rand(0,1)"], &["x"]).unwrap();
    set_report_sink(Box::new(Vec::new()));
    random.set_report(true);
    random
        .transform(&PointSet::from_rows([[1.0]]), true)
        .unwrap();
}

/// The bytes still allocated after `n` threads have run `worker` in turn and
/// exited, beyond those left by as many threads that do nothing.
fn left_by_threads(n: usize, worker: fn()) -> isize {
    let run = |n: usize, worker: fn()| {
        // An account lives as long as the threads charged to it, which may
        // be longer than this function.
        let account: &'static Account = Box::leak(Box::new(Account::new()));
        thread::spawn(move || {
            account.charge_this_thread();
            let start = account.bytes();
            for _ in 0..n {
                thread::spawn(move || {
                    account.charge_this_thread();
                    worker();
                })
                .join()
                .unwrap();
            }
            account.bytes() - start
        })
        .join()
        .unwrap()
    };
    run(n, worker) - run(n, || {})
}

/// The tables the library makes once for the process are made by the first
/// thread, before anything is counted.
#[test]
fn a_thread_that_exits_leaves_nothing_allocated() {
    thread::spawn(use_the_library).join().unwrap();
    assert_eq!(left_by_threads(4, use_the_library), 0);
}

/// The count above would see a thread's data left behind.
#[test]
fn the_count_sees_what_a_thread_leaves() {
    let leak: fn() = || std::mem::forget(std::hint::black_box(vec![1_u8; 100]));
    assert_eq!(left_by_threads(4, leak), 400);
}

/// Repeating the same work in one thread holds no more memory, so what the
/// library keeps for a thread does not grow with use.
#[test]
fn repeated_use_in_one_thread_holds_no_more_memory() {
    static ACCOUNT: Account = Account::new();
    let growth = thread::spawn(|| {
        use_the_library();
        ACCOUNT.charge_this_thread();
        for _ in 0..2 {
            use_the_library();
        }
        let before = ACCOUNT.bytes();
        for _ in 0..4 {
            use_the_library();
        }
        ACCOUNT.bytes() - before
    })
    .join()
    .unwrap();
    assert_eq!(growth, 0);
}

fn galactic() -> SkyFrame {
    let mut sky = SkyFrame::new(SkySystem::Galactic);
    sky.set_attributes("Epoch=2020.0").unwrap();
    sky
}

/// The SkyFrame converts as one made by the thread that uses it.
fn check_galactic(mut sky: SkyFrame) {
    assert_eq!(sky.get_attribute("System").unwrap(), "GALACTIC");
    let convert = |mut sky: SkyFrame| {
        let mut icrs = SkyFrame::new(SkySystem::Icrs);
        let cvt = sky.convert_to(&mut icrs, &[]).unwrap().unwrap();
        let out = cvt
            .transform(&PointSet::from_rows([[0.1, 0.2]]), true)
            .unwrap();
        [out.point(0)[0].to_bits(), out.point(0)[1].to_bits()]
    };
    assert_eq!(convert(sky), convert(galactic()));
}

/// The second thread has used no SkyFrame; this one has.
#[test]
fn an_object_outlives_the_thread_that_made_it() {
    let sky = thread::spawn(galactic).join().unwrap();
    thread::spawn(move || check_galactic(sky)).join().unwrap();

    check_galactic(galactic());
    check_galactic(thread::spawn(galactic).join().unwrap());
}

#[test]
fn a_copy_outlives_the_original_and_both_their_threads() {
    let original = thread::spawn(galactic).join().unwrap();
    let copy = thread::spawn(move || original.clone()).join().unwrap();
    thread::spawn(move || check_galactic(copy)).join().unwrap();
}

/// What a ChebyMap keeps from its first inverse, found by iteration, goes
/// with it to another thread, which inverts the ChebyMap and gets the inverse
/// a ChebyMap of its own gives.
#[test]
fn a_chebymap_takes_its_inverse_to_another_thread() {
    let new = || {
        let term = |coeff, power| PolyTerm {
            coeff,
            out_axis: 1,
            powers: vec![power],
        };
        let terms = [term(1.0, 1), term(0.125, 2)];
        let mut cm = ChebyMap::new(1, 1, &terms, None, &[0.0], &[10.0], None, None).unwrap();
        cm.set_niter_inverse(20);
        cm.set_tol_inverse(1e-12).unwrap();
        cm
    };
    let at_zero = |cm: &ChebyMap, forward| {
        let points = PointSet::from_columns(&[&[0.0]]).unwrap();
        cm.transform(&points, forward).unwrap().point(0)[0]
    };
    let mut used = new();
    let here = at_zero(&used, false);
    used.invert();
    let (there, own) = thread::spawn(move || (at_zero(&used, true), at_zero(&new(), false)))
        .join()
        .unwrap();

    // The tolerance is the C test's.
    let want = 5.0 * (1.0 + 0.25 / (1.0 + 1.125_f64.sqrt()));
    assert!((there - want).abs() <= 1e-10, "{there} is not {want}");
    assert_eq!(there.to_bits(), here.to_bits());
    assert_eq!(there.to_bits(), own.to_bits());
}

/// A thread that has read a header, and is still alive with what it read,
/// does not hold up another; and threads that read at the same time read the
/// same FrameSet.
#[test]
fn threads_alive_together_read_headers_with_dates() {
    let (tx, rx) = mpsc::channel();
    let (release, wait) = mpsc::channel::<()>();
    let first = tx.clone();
    let holder = thread::spawn(move || {
        let object = read_header();
        first.send(native_dump(&object).unwrap()).unwrap();
        // Until the release, or the end of the test if it fails.
        let _ = wait.recv();
    });
    let want = rx.recv_timeout(TIMEOUT).expect("the first thread's read");
    let second = tx.clone();
    thread::spawn(move || second.send(native_dump(&read_header()).unwrap()).unwrap());
    let got = rx.recv_timeout(TIMEOUT);
    assert_eq!(got.expect("the second thread waited for the first"), want);
    release.send(()).unwrap();
    holder.join().unwrap();

    const NTHREAD: usize = 8;
    let start = Arc::new(Barrier::new(NTHREAD));
    for _ in 0..NTHREAD {
        let (tx, start) = (tx.clone(), Arc::clone(&start));
        thread::spawn(move || {
            start.wait();
            for _ in 0..5 {
                tx.send(native_dump(&read_header()).unwrap()).unwrap();
            }
        });
    }
    for _ in 0..NTHREAD * 5 {
        let got = rx.recv_timeout(TIMEOUT);
        assert_eq!(got.expect("a thread stopped reading"), want);
    }
}

#[test]
fn a_fitschan_dropped_by_another_thread_writes_its_cards() {
    struct Count(Arc<AtomicUsize>);
    impl Sink for Count {
        fn write_line(&mut self, _line: &str) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let written = Arc::new(AtomicUsize::new(0));
    let mut fc = fitschan();
    fc.set_sink(Box::new(Count(Arc::clone(&written))));
    thread::spawn(move || drop(fc)).join().unwrap();
    assert_eq!(written.load(Ordering::SeqCst), CARDS.len());
}

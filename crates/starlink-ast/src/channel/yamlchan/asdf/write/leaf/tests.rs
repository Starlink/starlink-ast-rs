// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Each leaf writer's tree, written by the emission layer, against the
//! documents the C library wrote.
//!
//! A document of the oracle that is one transform written alone is built
//! here from the leaf writers in the shape the C library builds it, with the
//! arguments read off the Object of the case where its writer only copies
//! them, and written as literals where its writer computes them.

// The literals are the numbers as the oracle writes them.
#![allow(clippy::excessive_precision)]

use super::super::test_support::{
    assert_matches, assert_same, body, input, oracle_fragment, writer, written,
};
use super::super::tree::get_name;
use super::*;
use crate::channel::yamlchan::asdf::{DD2R, DR2D};
use crate::mappings::{ChebyMap, PermMap, PolyMap, ShiftMap, UnitMap, ZoomMap};

/// The KeyMap a writer gave, which must not be missing.
fn some(km: AstResult<Option<Tree>>) -> Tree {
    km.unwrap().expect("the writer writes the transform")
}

/// The Mapping of the oracle case `name`, downcast to `T`.
fn mapping<T: 'static + Clone>(name: &str) -> T {
    input(name)
        .as_mapping()
        .and_then(|m| m.as_any().downcast_ref::<T>())
        .unwrap_or_else(|| panic!("{name}: not the class expected"))
        .clone()
}

/// The `concatenate` of two scalings by `factor`, each named `name`, as the
/// conversion between radians and degrees of two axes is written.
fn r2d(w: &mut Writer, factor: f64, name: &str) -> Tree {
    let a = some(write_asdf_scale(w, factor, None, Some(name)));
    let b = some(write_asdf_scale(w, factor, None, Some(name)));
    some(write_asdf_concatenate(
        w,
        Part::KeyMap(a),
        Part::KeyMap(b),
        None,
        Some(name),
    ))
}

/// `inner` between conversions of two axes from radians to degrees and back,
/// as a transform between angles is written.
fn in_radians(w: &mut Writer, inner: Tree) -> Tree {
    let before = r2d(w, DR2D, "AST__DR2D");
    let first = some(write_asdf_compose(
        w,
        Part::KeyMap(before),
        Part::KeyMap(inner),
        None,
        None,
    ));
    let after = r2d(w, DD2R, "AST__DD2R");
    some(write_asdf_compose(
        w,
        Part::KeyMap(first),
        Part::KeyMap(after),
        None,
        None,
    ))
}

/// The oracle cases whose names start with `prefix`, with their expected
/// outcome.
fn cases(prefix: &str) -> Vec<(String, String)> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/yamlchan_write_oracle/cases.txt");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let line = line.split('#').next().unwrap_or("");
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            let expect = fields.find_map(|f| f.strip_prefix("expect="))?;
            name.starts_with(prefix)
                .then(|| (name.to_string(), expect.to_string()))
        })
        .collect()
}

#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn scale_shift_and_identity_match_the_oracle() {
    let mut w = writer(false);
    let zoom: ZoomMap = mapping("zoommap-1");
    let km = some(write_asdf_scale(&mut w, zoom.zoom(), None, None));
    assert_matches("zoommap-1", &written("transform", &km));

    let shift: ShiftMap = mapping("shiftmap-1");
    let km = some(write_asdf_shift(&mut w, shift.shifts()[0], None, None));
    assert_matches("shiftmap-1", &written("transform", &km));

    for name in ["unitmap-1", "unitmap-2", "unitmap-3"] {
        let unit: UnitMap = mapping(name);
        let km = some(write_asdf_identity(&mut w, unit.nin() as i32, None, None));
        assert_matches(name, &written("transform", &km));
    }
}

/// `permmap-swap`: a custom inverse given as a KeyMap comes before the
/// transform's own properties.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn remap_axes_with_an_inverse_matches_the_oracle() {
    let mut w = writer(false);
    let perm: PermMap = mapping("permmap-swap");
    let to_i32 = |p: &[i64]| p.iter().map(|&i| (i - 1) as i32).collect::<Vec<_>>();
    let inverse = some(write_asdf_remap_axes(
        &mut w,
        2,
        &to_i32(perm.inperm()),
        None,
        None,
    ));
    let km = some(write_asdf_remap_axes(
        &mut w,
        2,
        &to_i32(perm.outperm()),
        Some(Part::KeyMap(inverse)),
        None,
    ));
    assert_matches("permmap-swap", &written("transform", &km));
}

/// The PermMaps with constant outputs: a `remap_axes` and a left-nested
/// `concatenate` of `identity` and one-input `constant` transforms, and a
/// `constant` alone.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn constants_and_compounds_of_keymaps_match_the_oracle() {
    let mut w = writer(false);

    // permmap-one-constant: outputs fed by input 2, constant 1 (7.5) and
    // input 1; the inverse is the remap_axes of the PermMap inverted.
    let remap = some(write_asdf_remap_axes(&mut w, 2, &[1, 0, 0], None, None));
    let id1 = some(write_asdf_identity(&mut w, 1, None, None));
    let con = some(write_asdf_constant(&mut w, 1, 7.5, None, None));
    let cat = some(write_asdf_concatenate(
        &mut w,
        Part::KeyMap(id1),
        Part::KeyMap(con),
        None,
        None,
    ));
    let id2 = some(write_asdf_identity(&mut w, 1, None, None));
    let cat = some(write_asdf_concatenate(
        &mut w,
        Part::KeyMap(cat),
        Part::KeyMap(id2),
        None,
        None,
    ));
    let inverse = some(write_asdf_remap_axes(&mut w, 3, &[2, 0], None, None));
    let km = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(remap),
        Part::KeyMap(cat),
        Some(Part::KeyMap(inverse)),
        None,
    ));
    assert_matches("permmap-one-constant", &written("transform", &km));

    // permmap-single-constant: one constant output of two inputs, whose
    // inverse gives a bad value for its first output.
    let remap = some(write_asdf_remap_axes(&mut w, 1, &[0, 0], None, None));
    let id = some(write_asdf_identity(&mut w, 1, None, None));
    let bad = some(write_asdf_constant(&mut w, 1, BAD_VALUE, None, None));
    let cat = some(write_asdf_concatenate(
        &mut w,
        Part::KeyMap(id),
        Part::KeyMap(bad),
        None,
        None,
    ));
    let inverse = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(remap),
        Part::KeyMap(cat),
        None,
        None,
    ));
    let km = some(write_asdf_constant(
        &mut w,
        2,
        3.25,
        Some(Part::KeyMap(inverse)),
        None,
    ));
    assert_matches("permmap-single-constant", &written("transform", &km));

    // permmap-one-output: a remap_axes of one output writes its mapping as a
    // sequence.
    let remap = some(write_asdf_remap_axes(&mut w, 1, &[0, 0], None, None));
    let bad = some(write_asdf_constant(&mut w, 1, BAD_VALUE, None, None));
    let id = some(write_asdf_identity(&mut w, 1, None, None));
    let cat = some(write_asdf_concatenate(
        &mut w,
        Part::KeyMap(bad),
        Part::KeyMap(id),
        None,
        None,
    ));
    let inverse = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(remap),
        Part::KeyMap(cat),
        None,
        None,
    ));
    let km = some(write_asdf_remap_axes(
        &mut w,
        2,
        &[1],
        Some(Part::KeyMap(inverse)),
        None,
    ));
    assert_matches("permmap-one-output", &written("transform", &km));
}

/// `affine-bare` and `affine-shift-first`: an affine with a translation,
/// and one with none, which is written as zeros.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn affine_matches_the_oracle() {
    let mut w = writer(false);
    let mat = [0.6, -0.8, 0.8, 0.6];
    let km = some(write_asdf_affine(
        &mut w,
        2,
        &mat,
        Some(&[100.0, -50.0]),
        None,
        None,
    ));
    assert_matches("affine-bare", &written("transform", &km));

    let a = some(write_asdf_shift(&mut w, 100.0, None, None));
    let b = some(write_asdf_shift(&mut w, -50.0, None, None));
    let shifts = some(write_asdf_concatenate(
        &mut w,
        Part::KeyMap(a),
        Part::KeyMap(b),
        None,
        None,
    ));
    let affine = some(write_asdf_affine(&mut w, 2, &mat, None, None, None));
    let km = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(shifts),
        Part::KeyMap(affine),
        None,
        None,
    ));
    assert_matches("affine-shift-first", &written("transform", &km));
}

/// `rotate3d` and `sphmap`: transforms between angles in degrees, inside
/// the conversions from and to radians.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn rotate3d_and_spherical_cartesian_match_the_oracle() {
    let mut w = writer(false);
    let rot = some(write_asdf_rotate3d(
        &mut w,
        [0.0, 90.0, -25.397626993499998],
        None,
        None,
    ));
    let km = in_radians(&mut w, rot);
    assert_matches("rotate3d", &written("transform", &km));

    let sph = some(write_asdf_spherical_cartesian(&mut w, false, None, None));
    let after = r2d(&mut w, DD2R, "AST__DD2R");
    let km = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(sph),
        Part::KeyMap(after),
        None,
        None,
    ));
    assert_matches("sphmap", &written("transform", &km));
}

/// Every projection of the oracle written alone, with its parameters read
/// from the WcsMap of the case: those of two axes as C writes them, and
/// those C does not write with no class.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn projections_match_the_oracle() {
    let mut w = writer(false);
    let mut compared = 0;
    for (name, expect) in cases("wcsmap-") {
        let map: WcsMap = mapping(&name);
        let class = wcsmap_asdf_params(&map).unwrap();
        if expect != "asdf" {
            assert!(class.is_none(), "{name}: has an ASDF class");
            continue;
        }
        let (class, pv) = class.unwrap_or_else(|| panic!("{name}: no ASDF class"));
        // A WcsMap of more axes, or whose longitude axis is not its first,
        // is written with permutations around the projection, by the writer
        // of a WcsMap.
        if map.nin() != 2 || map.lonax() != 1 {
            if name == "wcsmap-azp-3axis" {
                assert_eq!(pv, [("mu", 2.0), ("gamma", 30.0)]);
            }
            continue;
        }
        let proj = some(write_asdf_projection(
            &mut w,
            Some(class),
            map.is_inverted(),
            &pv,
            None,
            None,
        ));
        let km = in_radians(&mut w, proj);
        assert_matches(&name, &written("transform", &km));
        compared += 1;
    }
    // Every case but the three of three axes and the one whose latitude
    // axis is its first.
    assert_eq!(compared, 30);
}

/// The djb2 hash of `key`, ignoring spaces, modulo the 16 buckets of a new
/// KeyMap.
// C: keymap.c `HashFun` (:3843) and MIN_TABLE_SIZE (:303).
fn bucket(key: &str) -> u64 {
    let mut hash: u64 = 5381;
    for c in key.bytes().filter(|&c| c != b' ') {
        hash = hash
            .wrapping_shl(5)
            .wrapping_add(hash)
            .wrapping_add(u64::from(c));
    }
    hash & 15
}

/// The order of the parameters of each projection is the order C's KeyMap
/// gives keys stored in the order C stores them: by bucket, and the last
/// stored first within a bucket.
// C: the order is that of the `astMapPut0D` calls of `WcsMapAsdfClass`
// (:19042-19114) and the iteration of keymap.c `GetKey` (:3669) over a table
// whose buckets `AddTableEntry` (:708) fills at the head.
#[test]
fn wcsmap_parameters_are_in_cs_hash_order() {
    use WcsProjection as P;
    let stored: &[(P, &[(&str, usize)])] = &[
        (P::Air, &[("theta_b", 1)]),
        (P::Sin, &[("xi", 1), ("eta", 2)]),
        (P::Szp, &[("mu", 1), ("phi0", 2), ("theta0", 3)]),
        (P::Azp, &[("mu", 1), ("gamma", 2)]),
        (P::Hpx, &[("H", 1), ("X", 2)]),
        (P::Coe, &[("sigma", 1), ("delta", 2)]),
        (P::Cod, &[("sigma", 1), ("delta", 2)]),
        (P::Coo, &[("sigma", 1), ("delta", 2)]),
        (P::Cop, &[("sigma", 1), ("delta", 2)]),
        (P::Cea, &[("lambda", 1)]),
        (P::Cyp, &[("mu", 1), ("lambda", 2)]),
        (P::Bon, &[("theta1", 1)]),
    ];
    for &(proj, keys) in stored {
        let mut order: Vec<(usize, (&str, usize))> = keys.iter().copied().enumerate().collect();
        order.sort_by_key(|&(i, (key, _))| (bucket(key), std::cmp::Reverse(i)));
        let order: Vec<(&str, usize)> = order.into_iter().map(|(_, k)| k).collect();
        let (_, written) = wcsmap_asdf_class(proj).unwrap();
        assert_eq!(written, order.as_slice(), "{proj:?}");
    }
    let without: usize = [
        P::Tan,
        P::Stg,
        P::Zea,
        P::Arc,
        P::Xph,
        P::Mer,
        P::Car,
        P::Pco,
        P::Ait,
        P::Mol,
        P::Par,
        P::Sfl,
        P::Csc,
        P::Qsc,
        P::Tsc,
    ]
    .iter()
    .map(|&p| wcsmap_asdf_class(p).unwrap().1.len())
    .sum();
    assert_eq!(without, 0);
    for proj in [P::Zpn, P::Ncp, P::Gls, P::Tpn, P::Unknown] {
        assert!(wcsmap_asdf_class(proj).is_none(), "{proj:?}");
    }
}

/// The polynomials of the oracle with no custom inverse, from the terms of
/// the case's PolyMap or ChebyMap: one output written alone, and several as
/// a `remap_axes` duplicating the inputs before a `concatenate` of one
/// polynomial per output.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn polynomials_match_the_oracle() {
    let mut w = writer(false);
    for name in [
        "polymap-1d",
        "polymap-2in-1out",
        "polymap-2in-2out",
        "polymap-1in-2out",
        "polymap-constant-2in",
        "polymap-iterinverse",
        "chebymap-1d",
        "chebymap-2d",
        "chebymap-2in-1out",
    ] {
        let obj = input(name);
        let map = obj.as_mapping().unwrap();
        let (nin, nout) = (map.nin(), map.nout());
        let (coeffs, domain) = if let Some(cheby) = map.as_any().downcast_ref::<ChebyMap>() {
            (cheby.coeffs(true), Some(cheby.domain(true)))
        } else {
            let poly = map.as_any().downcast_ref::<PolyMap>().unwrap();
            (poly.coeffs(true), None)
        };
        let cheby = domain.as_ref().map(|(l, u)| (l.as_slice(), u.as_slice()));
        let poly = |w: &mut Writer, iout| {
            some(write_asdf_polynomial(
                w, nin, iout, &coeffs, cheby, None, None,
            ))
        };
        let km = if nout == 1 {
            poly(&mut w, 0)
        } else {
            let mut all = poly(&mut w, 0);
            for iout in 1..nout {
                let op = poly(&mut w, iout);
                all = some(write_asdf_concatenate(
                    &mut w,
                    Part::KeyMap(all),
                    Part::KeyMap(op),
                    None,
                    None,
                ));
            }
            let outperm: Vec<i32> = (0..nout).flat_map(|_| 0..nin as i32).collect();
            let remap = some(write_asdf_remap_axes(
                &mut w, nin as i32, &outperm, None, None,
            ));
            some(write_asdf_compose(
                &mut w,
                Part::KeyMap(remap),
                Part::KeyMap(all),
                None,
                None,
            ))
        };
        assert_matches(name, &written("transform", &km));
    }
}

/// An output with no terms has no polynomial when there are two inputs or
/// more, and a polynomial of zeros when there is one.
#[test]
fn an_output_with_no_terms() {
    let mut w = writer(false);
    let term = PolyTerm {
        coeff: 2.0,
        powers: vec![1, 0],
        out_axis: 1,
    };
    let km = write_asdf_polynomial(&mut w, 2, 1, &[term], None, None, None).unwrap();
    assert!(km.is_none());
    let km = some(write_asdf_polynomial(&mut w, 1, 1, &[], None, None, None));
    let text = written("transform", &km);
    assert!(text.contains("\n    data: [0.0, 0.0]\n"), "{text}");
}

/// The Mappings given to `compose` and `concatenate` are written by the
/// writer of a Mapping, and a `concatenate` named as a conversion between
/// radians and degrees names them so: `wcsmap-tan` from two one-axis
/// ZoomMaps on each side. Only the first ZoomMap has an ID of its own, and
/// the `concatenate`'s name names both.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn compounds_of_mappings_match_the_oracle() {
    let mut w = writer(false);
    let mut named = ZoomMap::new(1, DR2D).unwrap();
    named.set_id("AST__DR2D");
    let plain = ZoomMap::new(1, DR2D).unwrap();
    let before = some(write_asdf_concatenate(
        &mut w,
        Part::Mapping(MapRef::new(&named)),
        Part::Mapping(MapRef::new(&plain)),
        None,
        Some("AST__DR2D"),
    ));
    let proj = some(write_asdf_projection(
        &mut w,
        Some("asdf/transform/gnomonic-1.2.0"),
        true,
        &[],
        None,
        None,
    ));
    let first = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(before),
        Part::KeyMap(proj),
        None,
        None,
    ));
    let zoom = ZoomMap::new(1, DD2R).unwrap();
    let after = some(write_asdf_concatenate(
        &mut w,
        Part::Mapping(MapRef::new(&zoom)),
        Part::Mapping(MapRef::new(&zoom)),
        None,
        Some("AST__DD2R"),
    ));
    let km = some(write_asdf_compose(
        &mut w,
        Part::KeyMap(first),
        Part::KeyMap(after),
        None,
        None,
    ));
    assert_matches("wcsmap-tan", &written("transform", &km));

    // Any other name is the compound's own.
    let km = some(write_asdf_concatenate(
        &mut w,
        Part::Mapping(MapRef::new(&named)),
        Part::Mapping(MapRef::new(&plain)),
        None,
        Some("other"),
    ));
    let text = written("transform", &km);
    assert_eq!(text.matches("name: AST__DR2D").count(), 1, "{text}");
    assert_eq!(text.matches("name: other").count(), 1, "{text}");
}

/// A compound one of whose transforms cannot be written cannot be written,
/// and its inverse is not written.
#[test]
fn a_compound_holding_what_cannot_be_written_is_missing() {
    fn refuse(
        _: &mut Writer,
        _: MapRef<'_>,
        _: Inverse<'_>,
        _: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        Ok(None)
    }
    let mut w = Writer::new(false, refuse);
    let zoom = ZoomMap::new(1, 2.0).unwrap();
    for concatenate in [false, true] {
        let write = if concatenate {
            write_asdf_concatenate
        } else {
            write_asdf_compose
        };
        let scale = some(write_asdf_scale(&mut w, 1.0, None, None));
        let km = write(
            &mut w,
            Part::KeyMap(scale),
            Part::Mapping(MapRef::new(&zoom)),
            None,
            None,
        )
        .unwrap();
        assert!(km.is_none());
        let scale = some(write_asdf_scale(&mut w, 1.0, None, None));
        let km = write(
            &mut w,
            Part::Mapping(MapRef::new(&zoom)),
            Part::KeyMap(scale),
            None,
            None,
        )
        .unwrap();
        assert!(km.is_none());
        let a = some(write_asdf_scale(&mut w, 1.0, None, None));
        let b = some(write_asdf_scale(&mut w, 1.0, None, None));
        let km = write(
            &mut w,
            Part::KeyMap(a),
            Part::KeyMap(b),
            Some(Part::Mapping(MapRef::new(&zoom))),
            None,
        )
        .unwrap();
        assert!(km.is_none());
    }
}

/// `divide-bare`: the operands are written with no inverse of their own.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn divide_matches_the_oracle() {
    let mut w = writer(false);
    let a = PermMap::new(&[1, 2, 3], &[1, 2, 3], &[]).unwrap();
    let b = PermMap::with_null_perms(3, None, 3, Some(&[1, 1, 1]), &[]).unwrap();
    let km = some(write_asdf_divide(
        &mut w,
        MapRef::new(&a),
        MapRef::new(&b),
        None,
        None,
    ));
    assert_matches("divide-bare", &written("transform", &km));
}

/// A `divide` whose operand, or whose inverse, cannot be written cannot be
/// written itself.
#[test]
fn a_divide_holding_what_cannot_be_written() {
    // The test writer of a Mapping, which cannot write a ZoomMap.
    let mut w = Writer::new(false, |w, map, inv, name| {
        if map.map.as_any().is::<ZoomMap>() {
            Ok(None)
        } else {
            super::super::test_support::write_mapping(w, map, inv, name)
        }
    });
    let perm = PermMap::new(&[1, 2], &[1, 2], &[]).unwrap();
    let zoom = ZoomMap::new(1, 2.0).unwrap();
    for (a, b) in [
        (&perm as &dyn Mapping, &zoom as &dyn Mapping),
        (&zoom, &perm),
    ] {
        let km =
            write_asdf_divide(&mut w, MapRef::new(a), MapRef::new(b), None, Some("d")).unwrap();
        assert!(km.is_none());
    }

    let km = write_asdf_divide(
        &mut w,
        MapRef::new(&perm),
        MapRef::new(&perm),
        Some(Part::Mapping(MapRef::new(&zoom))),
        None,
    )
    .unwrap();
    assert!(km.is_none());
}

/// An operand already known to be something keeps what is known about it.
#[test]
fn a_divide_operand_keeps_what_is_known_about_it() {
    let mut seen = Vec::new();
    fn record(
        _: &mut Writer,
        map: MapRef<'_>,
        _: Inverse<'_>,
        _: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        Err(AstError::new(ErrorCode::Inter, format!("{:?}", map.proxy)))
    }
    let mut w = Writer::new(false, record);
    let unit = UnitMap::new(1).unwrap();
    for proxy in [Proxy::Unset, Proxy::NoInv, Proxy::NotAsdf] {
        let err = write_asdf_divide(
            &mut w,
            MapRef { map: &unit, proxy },
            MapRef::new(&unit),
            None,
            None,
        )
        .unwrap_err();
        seen.push(err.message().to_string());
    }
    assert_eq!(seen, ["NoInv", "NoInv", "NotAsdf"]);
}

/// `corpus-fitswcs_imaging`: the transform of the first step.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn fitswcs_imaging_matches_the_oracle() {
    let mut w = writer(false);
    let mut tan = WcsMap::new(2, WcsProjection::Tan, 1, 2).unwrap();
    tan.invert();
    let km = some(write_asdf_fitswcs_imaging(
        &mut w,
        &[12099.5, -88700.5],
        &[270.0, 64.602373006500002],
        &[1.5277777777777777e-05, 1.5277777777777777e-05],
        &[1.0, 0.0, 0.0, 1.0],
        &tan,
        None,
        None,
    ));
    assert_same(
        "corpus-fitswcs_imaging",
        &body(&written("transform", &km)),
        &oracle_fragment("corpus-fitswcs_imaging", "transform"),
    );

    // A projection ASDF has no class for is written with no tag.
    let zpn = WcsMap::new(2, WcsProjection::Zpn, 1, 2).unwrap();
    let km = some(write_asdf_fitswcs_imaging(
        &mut w,
        &[0.0; 2],
        &[0.0; 2],
        &[1.0; 2],
        &[1.0, 0.0, 0.0, 1.0],
        &zpn,
        None,
        None,
    ));
    let text = written("transform", &km);
    assert!(
        text.contains("\n  projection:\n    direction: sky2pix\n"),
        "{text}"
    );
}

/// `corpus-frame-earth-location`: the location of an observer and a time
/// at that location, and `corpus-frame-fk4`: a time at no location.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn earth_location_and_time_match_the_oracle() {
    let name = "corpus-frame-earth-location";
    let obsgeo = [-5464487.7999999989, -2492806.5999999982, 2151240.2000000002];
    let km = some(write_asdf_earth_location(&obsgeo));
    assert_same(
        name,
        &body(&written("location", &km)),
        &oracle_fragment(name, "location"),
    );
    let km = some(write_asdf_time(59000.500800751441, &obsgeo));
    assert_same(
        name,
        &body(&written("obstime", &km)),
        &oracle_fragment(name, "obstime"),
    );

    let name = "corpus-frame-fk4";
    let km = some(write_asdf_time(37116.966546251162, &[BAD_VALUE, 0.0, 0.0]));
    assert_same(
        name,
        &body(&written("obstime", &km)),
        &oracle_fragment(name, "obstime"),
    );
}

#[test]
fn a_quantity_holds_a_number_or_an_ndarray() {
    let km = some(write_asdf_quantity(1, &[2], &[1.0, 2.0], "deg"));
    assert_eq!(
        body(&written("q", &km)),
        "q: !unit/quantity-1.1.0\n  value: !core/ndarray-1.0.0\n    data: [1.0, 2.0]\n  unit: deg\n"
    );
    let km = some(write_asdf_quantity(0, &[], &[3.0], "m"));
    assert_eq!(
        body(&written("q", &km)),
        "q: !unit/quantity-1.1.0\n  value: 3.0\n  unit: m\n"
    );
}

#[test]
fn an_ndarray_has_one_or_two_dimensions_or_none() {
    let km = write_asdf_ndarray(0, &[], &[4.0]).unwrap();
    assert_eq!(
        body(&written("a", &km)),
        "a: !core/ndarray-1.0.0\n  data: 4.0\n"
    );
    // A row of one number is a sequence of one.
    let km = write_asdf_ndarray(2, &[1, 2], &[1.0, 2.0]).unwrap();
    assert_eq!(
        body(&written("a", &km)),
        "a: !core/ndarray-1.0.0\n  data:\n  - [1.0]\n  - [2.0]\n"
    );
    let err = write_asdf_ndarray(3, &[1, 1, 1], &[1.0]).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inter);
    assert_eq!(
        err.message(),
        "astWrite(YamlChan): Can only write 1 or 2 dimensional ASDF ndarrays (supplied 'ndim' \
         is 3)."
    );
    let err = write_asdf_ndarray(2, &[2, 2], &[1.0]).unwrap_err();
    assert_eq!(err.code(), ErrorCode::Inter);
}

/// The name a writer of a Mapping gives is the one it is given, else the
/// Mapping's.
#[test]
fn the_test_writer_names_as_c_does() {
    let w = writer(true);
    let mut zoom = ZoomMap::new(1, 1.0).unwrap();
    zoom.set_ident("i");
    assert_eq!(get_name(&w, None, &zoom), Some("i"));
}

/// A Mapping written ahead as a custom inverse and given to the writer of a
/// `concatenate` as a component named as the conversion between radians and
/// degrees is written as it would have been as a Mapping: named, as both
/// are, and the same tree as the one written ahead but for the name.
#[test]
fn a_component_written_ahead_is_named_as_a_mapping_is() {
    let zoom = ZoomMap::new(1, DR2D).unwrap();
    let mut w = writer(true);
    let ahead = || Part::Written(Ahead::write(&mut writer(true), Ok(&zoom)));
    let named = some(write_asdf_concatenate(
        &mut w,
        ahead(),
        Part::Mapping(MapRef::new(&zoom)),
        None,
        Some("AST__DR2D"),
    ));
    let text = written("a", &named);
    assert_eq!(text.matches("name: AST__DR2D").count(), 3, "{text}");
    let unnamed = some(write_asdf_concatenate(
        &mut w,
        ahead(),
        Part::Mapping(MapRef::new(&zoom)),
        None,
        None,
    ));
    let text = written("a", &unnamed);
    assert_eq!(text.matches("name:").count(), 0, "{text}");
    let parts = text.split("- !transform/scale").collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    assert_eq!(
        parts[1].trim_end(),
        parts[2].trim_end().trim_end_matches("...").trim_end()
    );
}

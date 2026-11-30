// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The 3-D grid cases: the grid-only rows of the Plot3D test cases whose
//! input is built into the program, and a 3-D FITS header drawn in the unit
//! cube.

use starlink_ast::AnyObject;
use starlink_ast::attributes::Attributes;
use starlink_ast::channel::Channel;
use starlink_ast::fitschan::FitsChan;
use starlink_ast::from_native_string;
use starlink_ast::grf::{Scene, SceneGrf3d};
use starlink_ast::plot3d::{Draw3d, Plot3D};

/// The Plot3D test cases, one per line: name, input, attributes, graphics
/// box, base box, millimetres per world unit, actions, camera and erase,
/// separated by `|`.
const CASES: &str = include_str!("../../starlink-ast/tests/fixtures/plot3d/cases.txt");

/// The 3-D FITS header, drawn by the `cube` rows and the unit-cube case.
const SKYSPEC3D: &str =
    include_str!("../../starlink-ast/tests/fixtures/wcsconv/inputs/skyspec3d.head");

/// The inputs the cases may name, by their path below the fixtures
/// directory.
const INPUTS: [(&str, Input3d); 3] = [
    (
        "programs/testplot3d/plot3d-test1.ast",
        Input3d::Native(include_str!(
            "../../starlink-ast/tests/fixtures/programs/testplot3d/plot3d-test1.ast"
        )),
    ),
    (
        "plot3d/inputs/frame3d.ast",
        Input3d::Native(include_str!(
            "../../starlink-ast/tests/fixtures/plot3d/inputs/frame3d.ast"
        )),
    ),
    ("wcsconv/inputs/skyspec3d.head", Input3d::Fits(SKYSPEC3D)),
];

/// The text a 3-D case's coordinate system is read from.
#[derive(Debug, Clone, Copy)]
pub enum Input3d {
    /// A Native dump of a Frame or FrameSet.
    Native(&'static str),
    /// A FITS header, read through a FitsChan.
    Fits(&'static str),
}

/// One 3-D grid case.
#[derive(Debug, Clone, Copy)]
pub struct DemoCase3d {
    /// The case's name.
    pub name: &'static str,
    /// The coordinate system's text.
    pub input: Input3d,
    /// Plot3D attributes, in `astSet` syntax.
    pub attr: &'static str,
    /// The graphics box: the lower then the upper corner.
    pub gbox: [f32; 6],
    /// The base Frame box: the lower then the upper corner.
    pub bbox: [f64; 6],
    /// Millimetres per world unit for the text size, or `None` for the
    /// recorder's default.
    pub mm: Option<f64>,
}

fn six<T: std::str::FromStr>(field: &str) -> [T; 6]
where
    T::Err: std::fmt::Debug,
{
    let v: Vec<T> = field
        .split_whitespace()
        .map(|x| x.parse().expect("a box value"))
        .collect();
    v.try_into()
        .unwrap_or_else(|_| panic!("a box of six values: {field}"))
}

/// The value of the header card `NAXISn`, 100 if absent.
fn naxis(header: &str, n: usize) -> i32 {
    let key = format!("NAXIS{n}");
    header
        .lines()
        .find(|l| l.get(..8).is_some_and(|k| k.trim_end() == key) && l.get(8..10) == Some("= "))
        .and_then(|l| l.get(10..)?.split_whitespace().next()?.parse().ok())
        .unwrap_or(100)
}

/// The base box of a FITS header's pixel grid: 0.5 to `NAXISn` + 0.5 on
/// each of the three axes, each `NAXISn` 100 if absent.
pub fn naxis_box(header: &str) -> [f64; 6] {
    let n = [1, 2, 3].map(|i| f64::from(naxis(header, i)));
    [0.5, 0.5, 0.5, n[0] + 0.5, n[1] + 0.5, n[2] + 0.5]
}

/// The 3-D cases: each row of the Plot3D test cases whose only action is
/// `grid` and whose input is built in, in the file's order, then the 3-D
/// FITS header in the unit cube.
///
/// # Panics
///
/// When a selected row has a malformed box or scale; the unit tests check that this
/// does not happen.
pub fn cases3d() -> Vec<DemoCase3d> {
    CASES
        .lines()
        .filter(|l| !l.starts_with('#') && l.contains('|'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').map(str::trim).collect();
            if f[6] != "grid" {
                return None;
            }
            let input = INPUTS.iter().find(|(path, _)| *path == f[1])?.1;
            Some(DemoCase3d {
                name: f[0],
                input,
                attr: f[2],
                gbox: six(f[3]),
                bbox: six(f[4]),
                mm: (!f[5].is_empty()).then(|| f[5].parse().expect("a scale value")),
            })
        })
        .chain(std::iter::once(DemoCase3d {
            name: "3-D FITS header (cube)",
            input: Input3d::Fits(SKYSPEC3D),
            attr: "",
            gbox: [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            bbox: naxis_box(SKYSPEC3D),
            mm: None,
        }))
        .collect()
}

/// The Plot3D of a case, with `attr` applied.
///
/// # Errors
///
/// A message for the user when the input holds no coordinate system or
/// cannot be read, or the Plot3D cannot be built or take `attr`.
pub fn build_plot3d(case: &DemoCase3d, attr: &str) -> Result<Plot3D, String> {
    let message = |e: starlink_ast::error::AstError| e.message().to_owned();
    let object: AnyObject = match case.input {
        Input3d::Fits(header) => FitsChan::from_header(header)
            .and_then(|mut fc| fc.read())
            .map_err(message)?
            .ok_or_else(|| format!("{} holds no coordinate system", case.name))?,
        Input3d::Native(text) => from_native_string(text).map_err(message)?,
    };
    let frame = object
        .as_frame()
        .ok_or_else(|| format!("{} holds no coordinate system", case.name))?;
    let mut plot = Plot3D::new(frame, case.gbox, case.bbox).map_err(message)?;
    plot.set_attributes(attr).map_err(message)?;
    Ok(plot)
}

/// The scene of the grid of `case` with the attributes `attr`, recorded at
/// the case's scale, or at `default_mm` millimeters per world unit when it
/// gives none.
///
/// # Errors
///
/// The errors of [`build_plot3d`], and a message when the grid cannot be
/// drawn.
pub fn record_scene(case: &DemoCase3d, attr: &str, default_mm: f64) -> Result<Scene, String> {
    let mut plot = build_plot3d(case, attr)?;
    let mut grf = SceneGrf3d::new();
    grf.set_scale(case.mm.unwrap_or(default_mm));
    plot.draw_grid(&mut grf)
        .map_err(|e| e.message().to_owned())?;
    Ok(grf.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use starlink_ast::grf::SceneItem;
    use std::path::PathBuf;

    fn fixture(path: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../starlink-ast/tests/fixtures")
            .join(path);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[test]
    fn cases3d_has_the_grid_rows_and_the_cube() {
        let embedded = INPUTS.map(|(path, _)| path);
        let text = fixture("plot3d/cases.txt");
        let rows: Vec<Vec<&str>> = text
            .lines()
            .filter(|l| !l.starts_with('#') && l.contains('|'))
            .map(|l| l.split('|').map(str::trim).collect())
            .filter(|f: &Vec<&str>| f[6] == "grid" && embedded.contains(&f[1]))
            .collect();
        let cases = cases3d();
        assert_eq!(cases.len(), rows.len() + 1);
        for (case, row) in cases.iter().zip(&rows) {
            assert_eq!(case.name, row[0]);
            assert_eq!(case.attr, row[2]);
            assert_eq!(case.gbox, six::<f32>(row[3]));
            assert_eq!(case.bbox, six::<f64>(row[4]));
            assert_eq!(case.mm, row[5].parse().ok(), "{}", case.name);
        }
        let bigbox = cases.iter().find(|c| c.name == "bigbox").unwrap();
        assert_eq!(bigbox.mm, Some(2.0));
        let cube = cases.last().unwrap();
        assert_eq!(cube.name, "3-D FITS header (cube)");
        assert!(matches!(cube.input, Input3d::Fits(_)));
        assert_eq!(cube.gbox, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(cube.mm, None);
        for case in &cases {
            build_plot3d(case, case.attr).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        }
    }

    #[test]
    fn cube_case_uses_naxis_for_its_base_box() {
        let cube = *cases3d().last().unwrap();
        assert_eq!(cube.bbox, [0.5, 0.5, 0.5, 100.5, 100.5, 100.5]);
        let header = "NAXIS   =                    3\nNAXIS1  =                   20\n\
                      NAXIS3  =                    7\n";
        assert_eq!(naxis_box(header), [0.5, 0.5, 0.5, 20.5, 100.5, 7.5]);
    }

    #[test]
    fn a_3d_case_records_a_scene() {
        let test1 = *cases3d().iter().find(|c| c.name == "test1").unwrap();
        // The scale of the C library's reference log, whose lines are
        // counted.
        let scene = record_scene(&test1, test1.attr, 200.0).unwrap();
        let lines = scene
            .items()
            .iter()
            .filter(|item| matches!(item, SceneItem::Polyline(_)))
            .count();
        let logged = fixture("plot3d/expected/test1.log")
            .lines()
            .filter(|l| l.starts_with("G3DLine "))
            .count();
        assert_eq!(lines, logged);
    }
}

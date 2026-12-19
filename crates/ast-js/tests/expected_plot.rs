// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The values the package's plot tests compare against, computed here from the
//! Rust library through the binding's plain-Rust layer.
//!
//! The aitoff case of `crates/starlink-ast/tests/fixtures/plot/cases.txt` is
//! drawn twice: to SVG through the default `SvgGrf`, written to
//! `js/test/expected/plot/aitoff.svg`, and through `Recording`, the model of
//! text that `js/test/recording.mjs` computes alike, whose calls are written
//! to `aitoff.calls.json`, one call a line. The grid of a sky and spectral
//! cube is drawn through `Recording3d`, the 3-D model, to
//! `cube.calls3d.json`, and recorded in a scene projected to SVG at its
//! automatic orbit to `cube.svg`, and as the browser plotter in `web/plotter/`
//! draws the CUBE example, letterboxed in 600 by 600 pixels, to
//! `plotter_cube.svg`. The cube's grid is also drawn through `LogGrf3d`, at
//! its default scale, to `cube.log3d`, the log the plotter's WebGL backend is
//! held to, and `text3d.json` holds `LogGrf3d`'s character height and text
//! boxes, exactly, at text sizes and scales the log's six decimals cannot
//! tell apart.
//!
//! This test recomputes each file and fails when the committed one differs;
//! `AST_JS_REGENERATE=1` rewrites them instead.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ast_js::fits::{new_fitschan, put_card_array, read};
use ast_js::grf::{attr_name, cap_name, just_code, prim_name};
use ast_js::objects::Wrapped;
use ast_js::plot::{new_plot, new_plot3d};
use serde_json::{Value, json};
use starlink_ast::error::AstResult;
use starlink_ast::frames::FrameSet;
use starlink_ast::grf::{
    Grf, Grf3d, GrfAttr, GrfCap, GrfPrimitive, Justification, LogGrf3d, Orbit, ProjectOptions,
    SceneGrf3d, SvgGrf, SvgOptions, TextBox, TextBox3d, legible_scale, project_scene,
};
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::plot3d::{Draw3d, Plot3D};

const AITOFF: &str = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/aitoff.head";
const GRAPHBOX: [f64; 4] = [0.1, 0.1, 0.9, 0.9];
const BASEBOX: [f64; 4] = [10.0, -10.0, 300.0, 280.0];
const SETTINGS: &str = "Grid=1,tickall=0,border=1,tol=0.001";

const CUBE: &str = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/skyspec3d.head";
const GRAPHBOX3: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
const BASEBOX3: [f64; 6] = [0.5, 0.5, 0.5, 100.5, 100.5, 100.5];

/// The height of a character at text size 1, in graphics coordinates.
const CHAR: f64 = 0.02;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The FrameSet a header fixture describes, read as the Node tests read it.
fn header_frameset(path: &str) -> Box<FrameSet> {
    let text = std::fs::read_to_string(repo_root().join(path)).unwrap();
    let mut chan = new_fitschan("").unwrap();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    put_card_array(&mut chan, &lines).unwrap();
    match read(&mut chan).unwrap() {
        Some(Wrapped::FrameSet(frameset)) => frameset,
        other => panic!("{path}: expected a FrameSet, read {other:?}"),
    }
}

/// The Plot of the aitoff case, made as the Node test makes it.
fn aitoff_plot() -> Plot {
    new_plot(
        header_frameset(AITOFF).as_ref(),
        &GRAPHBOX,
        &BASEBOX,
        SETTINGS,
    )
    .unwrap()
}

/// The cube's Plot3D, made as the Node test makes it.
fn cube_plot3d() -> Plot3D {
    new_plot3d(header_frameset(CUBE).as_ref(), &GRAPHBOX3, &BASEBOX3, "").unwrap()
}

/// The box of `n` characters as `textBox` in `js/test/recording.mjs` makes
/// it, in the same order of operations.
#[allow(clippy::too_many_arguments)]
fn text_box(n: f64, size: f64, x: f64, y: f64, just: &str, upx: f64, upy: f64) -> TextBox {
    let w = 0.6 * CHAR * size * n;
    let h = CHAR * size;
    let len = (upx * upx + upy * upy).sqrt();
    let ux = upx / len;
    let uy = upy / len;
    let rx = uy;
    let ry = -ux;
    let just = just.as_bytes();
    let hoff = match just[1] {
        b'L' => 0.0,
        b'C' => -w / 2.0,
        _ => -w,
    };
    let voff = match just[0] {
        b'C' => -h / 2.0,
        b'T' => -h,
        _ => 0.0,
    };
    let bx = x + hoff * rx + voff * ux;
    let by = y + hoff * ry + voff * uy;
    let xs = [bx, bx + w * rx, bx + w * rx + h * ux, bx + h * ux];
    let ys = [by, by + w * ry, by + w * ry + h * uy, by + h * uy];
    TextBox {
        x: xs.map(|v| v as f32),
        y: ys.map(|v| v as f32),
    }
}

/// The box of `n` characters in 3-D as `textBox3d` in
/// `js/test/recording.mjs` makes it, in the same order of operations.
fn text_box3d(
    n: f64,
    size: f64,
    reference: [f64; 3],
    just: &str,
    up: [f64; 3],
    norm: [f64; 3],
) -> TextBox3d {
    let w = 0.6 * CHAR * size * n;
    let h = CHAR * size;
    let nlen = (norm[0] * norm[0] + norm[1] * norm[1] + norm[2] * norm[2]).sqrt();
    let nx = norm[0] / nlen;
    let ny = norm[1] / nlen;
    let nz = norm[2] / nlen;
    let d = up[0] * nx + up[1] * ny + up[2] * nz;
    let px = up[0] - d * nx;
    let py = up[1] - d * ny;
    let pz = up[2] - d * nz;
    let plen = (px * px + py * py + pz * pz).sqrt();
    let ux = px / plen;
    let uy = py / plen;
    let uz = pz / plen;
    let rx = uy * nz - uz * ny;
    let ry = uz * nx - ux * nz;
    let rz = ux * ny - uy * nx;
    let just = just.as_bytes();
    let hoff = match just[1] {
        b'L' => 0.0,
        b'C' => -w / 2.0,
        _ => -w,
    };
    let voff = match just[0] {
        b'C' => -h / 2.0,
        b'T' => -h,
        _ => 0.0,
    };
    let bx = reference[0] + hoff * rx + voff * ux;
    let by = reference[1] + hoff * ry + voff * uy;
    let bz = reference[2] + hoff * rz + voff * uz;
    let xs = [bx, bx + w * rx, bx + w * rx + h * ux, bx + h * ux];
    let ys = [by, by + w * ry, by + w * ry + h * uy, by + h * uy];
    let zs = [bz, bz + w * rz, bz + w * rz + h * uz, bz + h * uz];
    TextBox3d {
        x: xs.map(|v| v as f32),
        y: ys.map(|v| v as f32),
        z: zs.map(|v| v as f32),
        baseline: [bx, by, bz].map(|v| v as f32),
    }
}

/// What the recording backends of `js/test/recording.mjs` share: the calls,
/// the attributes, and the answers to `attr` and `cap`.
#[derive(Default)]
struct Recorder {
    calls: Vec<Value>,
    attributes: HashMap<(GrfAttr, GrfPrimitive), f64>,
}

impl Recorder {
    fn record(&mut self, name: &str, args: Vec<Value>) {
        let mut call = vec![json!(name)];
        call.extend(args);
        self.calls.push(Value::Array(call));
    }

    /// The text size the model lays text out at.
    fn text_size(&self) -> f64 {
        self.attributes
            .get(&(GrfAttr::Size, GrfPrimitive::Text))
            .copied()
            .unwrap_or(1.0)
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> f64 {
        self.record(
            "attr",
            vec![
                json!(attr_name(attr)),
                value.map_or(Value::Null, |v| json!(v)),
                json!(prim_name(prim)),
            ],
        );
        let old = self.attributes.get(&(attr, prim)).copied().unwrap_or(1.0);
        if let Some(value) = value {
            self.attributes.insert((attr, prim), value);
        }
        old
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.record("cap", vec![json!(cap_name(cap)), json!(value)]);
        matches!(cap, GrfCap::MJust | GrfCap::Scales)
    }

    /// The calls as the expected file holds them: JSON, one call a line.
    fn calls_file(&self) -> String {
        let lines: Vec<String> = self
            .calls
            .iter()
            .map(|call| serde_json::to_string(call).unwrap())
            .collect();
        format!("[\n{}\n]\n", lines.join(",\n"))
    }
}

/// The 2-D recording backend of `js/test/recording.mjs`.
#[derive(Default)]
struct Recording(Recorder);

fn points(values: &[f32]) -> Value {
    Value::Array(values.iter().map(|&v| json!(f64::from(v))).collect())
}

/// Three numbers as the JavaScript backend receives them.
fn triple(values: [f32; 3]) -> Value {
    points(&values)
}

impl Recording {
    fn text_args(text: &str, x: f32, y: f32, just: Justification, up: [f32; 2]) -> Vec<Value> {
        vec![
            json!(text),
            json!(f64::from(x)),
            json!(f64::from(y)),
            json!(just_code(just)),
            json!(f64::from(up[0])),
            json!(f64::from(up[1])),
        ]
    }
}

impl Grf for Recording {
    fn line(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        self.0.record("line", vec![points(x), points(y)]);
        Ok(())
    }

    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        self.0
            .record("mark", vec![points(x), points(y), json!(marker)]);
        Ok(())
    }

    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<()> {
        self.0.record("text", Self::text_args(text, x, y, just, up));
        Ok(())
    }

    fn text_extent(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<TextBox> {
        self.0
            .record("textExtent", Self::text_args(text, x, y, just, up));
        let size = self.0.text_size();
        // JavaScript's length counts UTF-16 code units.
        let n = text.encode_utf16().count() as f64;
        Ok(text_box(
            n,
            size,
            f64::from(x),
            f64::from(y),
            &just_code(just),
            f64::from(up[0]),
            f64::from(up[1]),
        ))
    }

    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        self.0.record("charHeight", vec![]);
        Ok([CHAR as f32, CHAR as f32])
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        self.0.record("scales", vec![]);
        Ok([1.0, 1.0])
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        Ok(self.0.attr(attr, value, prim))
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.0.cap(cap, value)
    }

    fn fill_polygon(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        self.0.record("fillPolygon", vec![points(x), points(y)]);
        Ok(())
    }

    fn begin_buffer(&mut self) -> AstResult<()> {
        self.0.record("beginBuffer", vec![]);
        Ok(())
    }

    fn end_buffer(&mut self) -> AstResult<()> {
        self.0.record("endBuffer", vec![]);
        Ok(())
    }

    fn flush(&mut self) -> AstResult<()> {
        self.0.record("flush", vec![]);
        Ok(())
    }
}

/// The 3-D recording backend of `js/test/recording.mjs`.
#[derive(Default)]
struct Recording3d(Recorder);

impl Recording3d {
    fn text_args(
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> Vec<Value> {
        vec![
            json!(text),
            triple(reference),
            json!(just_code(just)),
            triple(up),
            triple(norm),
        ]
    }
}

impl Grf3d for Recording3d {
    fn line(&mut self, x: &[f32], y: &[f32], z: &[f32]) -> AstResult<()> {
        self.0.record("line", vec![points(x), points(y), points(z)]);
        Ok(())
    }

    fn mark(
        &mut self,
        x: &[f32],
        y: &[f32],
        z: &[f32],
        marker: i32,
        norm: [f32; 3],
    ) -> AstResult<()> {
        self.0.record(
            "mark",
            vec![points(x), points(y), points(z), json!(marker), triple(norm)],
        );
        Ok(())
    }

    fn text(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<()> {
        self.0
            .record("text", Self::text_args(text, reference, just, up, norm));
        Ok(())
    }

    fn text_extent(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<TextBox3d> {
        self.0.record(
            "textExtent",
            Self::text_args(text, reference, just, up, norm),
        );
        // JavaScript's length counts UTF-16 code units.
        let n = text.encode_utf16().count() as f64;
        Ok(text_box3d(
            n,
            self.0.text_size(),
            reference.map(f64::from),
            &just_code(just),
            up.map(f64::from),
            norm.map(f64::from),
        ))
    }

    fn char_height(&mut self) -> AstResult<f32> {
        self.0.record("charHeight", vec![]);
        Ok(CHAR as f32)
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        Ok(self.0.attr(attr, value, prim))
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.0.cap(cap, value)
    }

    fn flush(&mut self) -> AstResult<()> {
        self.0.record("flush", vec![]);
        Ok(())
    }
}

/// Each file's name in `js/test/expected/plot/` and its contents.
fn computed() -> Vec<(&'static str, String)> {
    let mut svg = SvgGrf::new(Vec::new(), SvgOptions::default()).unwrap();
    aitoff_plot().draw_grid(&mut svg).unwrap();
    let svg = String::from_utf8(svg.finish().unwrap()).unwrap();

    let mut recording = Recording::default();
    aitoff_plot().draw_grid(&mut recording).unwrap();

    let mut recording3d = Recording3d::default();
    cube_plot3d().draw_grid(&mut recording3d).unwrap();

    // The cube in a scene at the legible scale of its automatic view,
    // projected 600 by 450 with screen-aligned text, as the Node test does.
    let (orbit, window, center) = Orbit::auto([0.0; 3], [1.0; 3]).unwrap();
    let mut scene = SceneGrf3d::new();
    scene.set_scale(legible_scale(&window));
    cube_plot3d().draw_grid(&mut scene).unwrap();
    let mut options = SvgOptions::default();
    options.width = 600;
    options.height = 450;
    let mut cube_svg = SvgGrf::new(Vec::new(), options).unwrap();
    let mut project = ProjectOptions::default();
    project.page_width = 600;
    project.page_height = 450;
    project.erase = false;
    project.screen_aligned_text = true;
    let camera = orbit.camera(center).unwrap();
    project_scene(scene.scene(), &camera, &window, &mut cube_svg, &project).unwrap();
    let cube_svg = String::from_utf8(cube_svg.finish().unwrap()).unwrap();

    // As the page draws the CUBE example, whose cards are the cube's and
    // whose Plot settings are empty: the scene seen by the automatic camera
    // on the largest page of the window's aspect within 600 by 600 pixels,
    // with minus signs as U+2212, text over a box the SVG clears, and
    // positions to a hundredth of a pixel.
    let aspect = f64::from((window.x2() - window.x1()) / (window.y2() - window.y1())).abs();
    let (width, height) = if 600.0 > aspect * 600.0 {
        ((aspect * 600.0).round(), 600.0)
    } else {
        (600.0, (600.0 / aspect).round())
    };
    let (width, height) = (width as u32, height as u32);
    let mut options = SvgOptions::default();
    options.width = width;
    options.height = height;
    options.erase_under_text = true;
    options.equal_aspect = false;
    options.unicode = true;
    options.subpixel = true;
    let mut plotter_svg = SvgGrf::new(Vec::new(), options).unwrap();
    project.page_width = width;
    project.page_height = height;
    project_scene(scene.scene(), &camera, &window, &mut plotter_svg, &project).unwrap();
    let plotter_svg = String::from_utf8(plotter_svg.finish().unwrap()).unwrap();

    let mut log3d = LogGrf3d::new(Vec::new());
    cube_plot3d().draw_grid(&mut log3d).unwrap();
    let log3d = String::from_utf8(log3d.finish().unwrap()).unwrap();

    vec![
        ("aitoff.svg", svg),
        ("aitoff.calls.json", recording.0.calls_file()),
        ("cube.calls3d.json", recording3d.0.calls_file()),
        ("cube.svg", cube_svg),
        ("plotter_cube.svg", plotter_svg),
        ("cube.log3d", log3d),
        ("text3d.json", text3d_file()),
    ]
}

/// `LogGrf3d`'s character height and the boxes of three texts, one JSON
/// object a line, at text sizes (a size at or below zero counting as 1) and
/// scales in mm per world unit; every value an `f32`, written as the `f64`
/// it widens to, so that JavaScript reads it exactly.
fn text3d_file() -> String {
    let wide = |v: &[f32]| v.iter().map(|&x| f64::from(x)).collect::<Vec<f64>>();
    let texts: [(&str, &str, [f32; 3], [f32; 3]); 3] = [
        ("12:00", "BL", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ("Right ascension", "TC", [0.3, 0.9, 0.1], [0.2, -0.1, 0.95]),
        ("-30", "MR", [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
    ];
    let reference: [f32; 3] = [0.25, -0.5, 0.75];
    let mut lines = String::new();
    for scale in [200.0, 137.0] {
        for size in [1.0, 1.3, 2.5, 0.7, 0.0, -2.0] {
            let mut grf = LogGrf3d::new(std::io::sink());
            grf.set_scale(scale);
            grf.attr(GrfAttr::Size, Some(size), GrfPrimitive::Text)
                .unwrap();
            let char_height = f64::from(grf.char_height().unwrap());
            for (text, just, up, norm) in texts {
                let bx = grf
                    .text_extent(
                        text,
                        reference,
                        Justification::from_code(just).unwrap(),
                        up,
                        norm,
                    )
                    .unwrap();
                let line = json!({
                    "scale": scale,
                    "size": size,
                    "charHeight": char_height,
                    "text": text,
                    "ref": wide(&reference),
                    "just": just,
                    "up": wide(&up),
                    "norm": wide(&norm),
                    "box": {
                        "x": wide(&bx.x),
                        "y": wide(&bx.y),
                        "z": wide(&bx.z),
                        "baseline": wide(&bx.baseline),
                    },
                });
                lines.push_str(&line.to_string());
                lines.push('\n');
            }
        }
    }
    lines
}

#[test]
fn the_committed_plot_values_are_the_librarys() {
    let regenerate = std::env::var_os("AST_JS_REGENERATE").is_some();
    let dir = repo_root().join("js/test/expected/plot");
    let mut failures = Vec::new();
    for (name, text) in computed() {
        let path = dir.join(name);
        if regenerate {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, text).unwrap();
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(committed) if committed == text => {}
            Ok(_) => failures.push(format!("{name} differs")),
            Err(e) => failures.push(format!("{}: {e}", path.display())),
        }
    }
    assert!(
        failures.is_empty(),
        "the expected plot files differ from the library's (AST_JS_REGENERATE=1 rewrites them):\n  {}",
        failures.join("\n  ")
    );
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The values the package's plot tests compare against, computed here from the
//! Rust library through the binding's plain-Rust layer.
//!
//! The aitoff case of `crates/starlink-ast/tests/fixtures/plot/cases.txt` is
//! drawn twice: to SVG through the default `SvgGrf`, written to
//! `js/test/expected/plot/aitoff.svg`, and through `Recording`, the model of
//! text that `js/test/recording.mjs` computes alike, whose calls are written
//! to `aitoff.calls.json`, one call a line.
//!
//! This test recomputes each file and fails when the committed one differs;
//! `AST_JS_REGENERATE=1` rewrites them instead.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ast_js::fits::{new_fitschan, put_card_array, read};
use ast_js::grf::{attr_name, cap_name, just_code, prim_name};
use ast_js::objects::Wrapped;
use ast_js::plot::new_plot;
use serde_json::{Value, json};
use starlink_ast::error::AstResult;
use starlink_ast::grf::{
    Grf, GrfAttr, GrfCap, GrfPrimitive, Justification, SvgGrf, SvgOptions, TextBox,
};
use starlink_ast::plot::{Draw, Plot};

const AITOFF: &str = "crates/starlink-ast/tests/fixtures/wcsconv/inputs/aitoff.head";
const GRAPHBOX: [f64; 4] = [0.1, 0.1, 0.9, 0.9];
const BASEBOX: [f64; 4] = [10.0, -10.0, 300.0, 280.0];
const SETTINGS: &str = "Grid=1,tickall=0,border=1,tol=0.001";

/// The height of a character at text size 1, in graphics coordinates.
const CHAR: f64 = 0.02;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The Plot of the aitoff case, read and made as the Node test makes it.
fn aitoff_plot() -> Plot {
    let text = std::fs::read_to_string(repo_root().join(AITOFF)).unwrap();
    let mut chan = new_fitschan("").unwrap();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    put_card_array(&mut chan, &lines).unwrap();
    let frameset = match read(&mut chan).unwrap() {
        Some(Wrapped::FrameSet(frameset)) => frameset,
        other => panic!("{AITOFF}: expected a FrameSet, read {other:?}"),
    };
    new_plot(frameset.as_ref(), &GRAPHBOX, &BASEBOX, SETTINGS).unwrap()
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

/// The recording backend of `js/test/recording.mjs`.
#[derive(Default)]
struct Recording {
    calls: Vec<Value>,
    attributes: HashMap<(GrfAttr, GrfPrimitive), f64>,
}

fn points(values: &[f32]) -> Value {
    Value::Array(values.iter().map(|&v| json!(f64::from(v))).collect())
}

impl Recording {
    fn record(&mut self, name: &str, args: Vec<Value>) {
        let mut call = vec![json!(name)];
        call.extend(args);
        self.calls.push(Value::Array(call));
    }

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
        self.record("line", vec![points(x), points(y)]);
        Ok(())
    }

    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        self.record("mark", vec![points(x), points(y), json!(marker)]);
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
        self.record("text", Self::text_args(text, x, y, just, up));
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
        self.record("textExtent", Self::text_args(text, x, y, just, up));
        let size = self
            .attributes
            .get(&(GrfAttr::Size, GrfPrimitive::Text))
            .copied()
            .unwrap_or(1.0);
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
        self.record("charHeight", vec![]);
        Ok([CHAR as f32, CHAR as f32])
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        self.record("scales", vec![]);
        Ok([1.0, 1.0])
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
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
        Ok(old)
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.record("cap", vec![json!(cap_name(cap)), json!(value)]);
        matches!(cap, GrfCap::MJust | GrfCap::Scales)
    }

    fn fill_polygon(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        self.record("fillPolygon", vec![points(x), points(y)]);
        Ok(())
    }

    fn begin_buffer(&mut self) -> AstResult<()> {
        self.record("beginBuffer", vec![]);
        Ok(())
    }

    fn end_buffer(&mut self) -> AstResult<()> {
        self.record("endBuffer", vec![]);
        Ok(())
    }

    fn flush(&mut self) -> AstResult<()> {
        self.record("flush", vec![]);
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
    let lines: Vec<String> = recording
        .calls
        .iter()
        .map(|call| serde_json::to_string(call).unwrap())
        .collect();
    let calls = format!("[\n{}\n]\n", lines.join(",\n"));

    vec![("aitoff.svg", svg), ("aitoff.calls.json", calls)]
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

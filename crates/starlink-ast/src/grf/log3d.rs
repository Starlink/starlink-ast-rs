// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A 3-D backend that logs each drawing call.

use std::io::Write;

use super::model3d::{Attr3d, DEFAULT_MM_PER_WORLD, char_height, text_extent};
use super::{
    Grf3d, GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox3d, check_points3, io_error,
};
use crate::error::AstResult;
use crate::frames::axis_format::sprintf_double;

/// A [`Grf3d`] that draws nothing and writes one line of text for each
/// drawing call, describing it.
///
/// It measures text in the text's own plane, with characters 4 mm high at a
/// text size of 1 and each 0.6 times its height wide, converted to world
/// units by a scale in millimeters per world unit, 200 unless
/// [`set_scale`](LogGrf3d::set_scale) says otherwise.
/// Its log is line for line what the C library's 3-D logging graphics
/// module writes for the same calls, which makes it suited to testing a
/// Plot3D.
///
/// Call [`finish`](LogGrf3d::finish) when drawing is done, to flush the log
/// and get the writer back.
///
/// # Examples
///
/// ```
/// use starlink_ast::grf::{Grf3d, LogGrf3d};
///
/// let mut grf = LogGrf3d::new(Vec::new());
/// grf.line(&[0.0, 1.0], &[0.0, 0.5], &[0.0, 0.25]).unwrap();
/// let log = String::from_utf8(grf.finish().unwrap()).unwrap();
/// assert_eq!(log, "G3DLine n=2 (0.000,0.000,0.000) (1.000,0.500,0.250)\n");
/// ```
// C: the call log of `grf3d_log.c`; its SVG output is not ported here.
#[derive(Debug)]
pub struct LogGrf3d<W: Write> {
    out: W,
    attrs: Attr3d,
    mm_per_world: f64,
}

/// `%.3f` of a world coordinate, as C prints a `float`.
fn f3(v: f32) -> String {
    sprintf_double("%.3f", f64::from(v))
}

/// ` (x,y,z)` for each point.
// C: LogPoints (grf3d_log.c:666).
fn points(x: &[f32], y: &[f32], z: &[f32]) -> String {
    let mut s = String::new();
    for ((&xi, &yi), &zi) in x.iter().zip(y).zip(z) {
        s.push_str(&format!(" ({},{},{})", f3(xi), f3(yi), f3(zi)));
    }
    s
}

/// `(x,y,z)` of one point or vector.
fn triple(v: [f32; 3]) -> String {
    format!("({},{},{})", f3(v[0]), f3(v[1]), f3(v[2]))
}

fn attr_name(attr: GrfAttr) -> &'static str {
    match attr {
        GrfAttr::Style => "STYLE",
        GrfAttr::Width => "WIDTH",
        GrfAttr::Size => "SIZE",
        GrfAttr::Font => "FONT",
        GrfAttr::Colour => "COLOUR",
    }
}

fn prim_name(prim: GrfPrimitive) -> &'static str {
    match prim {
        GrfPrimitive::Text => "TEXT",
        GrfPrimitive::Line => "LINE",
        GrfPrimitive::Mark => "MARK",
    }
}

impl<W: Write> LogGrf3d<W> {
    /// A backend that writes its log to `out`, with every attribute of
    /// every primitive 1 and a scale of 200 mm per world unit.
    // C: astGrf3DLogInit, with the scale at its static default.
    pub fn new(out: W) -> Self {
        Self {
            out,
            attrs: Attr3d::new(),
            mm_per_world: DEFAULT_MM_PER_WORLD,
        }
    }

    /// Set the scale between world coordinates and physical size, in
    /// millimeters per world unit, by which text is measured.
    // C: astGrf3DLogSetScale.
    pub fn set_scale(&mut self, mm_per_world: f64) {
        self.mm_per_world = mm_per_world;
    }

    /// The scale between world coordinates and physical size, in
    /// millimeters per world unit.
    pub fn scale(&self) -> f64 {
        self.mm_per_world
    }

    /// Flush the log and return the writer.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Grfer` when the writer cannot be flushed.
    pub fn finish(mut self) -> AstResult<W> {
        self.out.flush().map_err(io_error)?;
        Ok(self.out)
    }

    fn write(&mut self, line: &str) -> AstResult<()> {
        self.out.write_all(line.as_bytes()).map_err(io_error)
    }
}

impl<W: Write> Grf3d for LogGrf3d<W> {
    // C: astG3DLine (grf3d_log.c:732) logs every call, even with no points.
    fn line(&mut self, x: &[f32], y: &[f32], z: &[f32]) -> AstResult<()> {
        check_points3("line", x, y, z)?;
        self.write(&format!("G3DLine n={}{}\n", x.len(), points(x, y, z)))
    }

    // C: astG3DMark (grf3d_log.c:757).
    fn mark(
        &mut self,
        x: &[f32],
        y: &[f32],
        z: &[f32],
        marker: i32,
        norm: [f32; 3],
    ) -> AstResult<()> {
        check_points3("mark", x, y, z)?;
        self.write(&format!(
            "G3DMark type={marker} norm={} n={}{}\n",
            triple(norm),
            x.len(),
            points(x, y, z)
        ))
    }

    // C: astG3DText (grf3d_log.c:786).
    fn text(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<()> {
        let [jv, jh] = just.code();
        self.write(&format!(
            "G3DText \"{text}\" ref={} just={}{} up={} norm={}\n",
            triple(reference),
            jv as char,
            jh as char,
            triple(up),
            triple(norm)
        ))
    }

    // C: astG3DTxExt (grf3d_log.c:905): an empty text is all zeros without
    // measuring, and a failed measurement returns before the log line.
    fn text_extent(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<TextBox3d> {
        let bx = text_extent(
            "astG3DTxExt",
            text,
            reference,
            just,
            up,
            norm,
            self.attrs.get(GrfAttr::Size, GrfPrimitive::Text),
            self.mm_per_world,
        )?;
        let [jv, jh] = just.code();
        let corner = |i: usize| triple([bx.x[i], bx.y[i], bx.z[i]]);
        let line = format!(
            "G3DTxExt \"{text}\" ref={} just={}{} box={}-{}-{}-{} bl={}\n",
            triple(reference),
            jv as char,
            jh as char,
            corner(0),
            corner(1),
            corner(2),
            corner(3),
            triple(bx.baseline)
        );
        self.write(&line)?;
        Ok(bx)
    }

    // C: astG3DQch (grf3d_log.c:780).
    fn char_height(&mut self) -> AstResult<f32> {
        let ch = char_height(
            self.attrs.get(GrfAttr::Size, GrfPrimitive::Text),
            self.mm_per_world,
        );
        self.write(&format!(
            "G3DQch ch={}\n",
            sprintf_double("%.6f", f64::from(ch))
        ))?;
        Ok(ch)
    }

    // C: astG3DAttr (grf3d_log.c:678) logs only when it sets a value.
    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        let (old, set) = self.attrs.set(attr, value, prim);
        if let Some(v) = set {
            self.write(&format!(
                "G3DAttr {}={} prim={}\n",
                attr_name(attr),
                sprintf_double("%.4f", v),
                prim_name(prim)
            ))?;
        }
        Ok(old)
    }

    // C: astG3DCap (grf3d_log.c:718) has no capabilities.
    fn cap(&mut self, _cap: GrfCap, _value: i32) -> bool {
        false
    }

    // C: astG3DFlush (grf3d_log.c:724).
    fn flush(&mut self) -> AstResult<()> {
        self.write("G3DFlush\n")?;
        self.out.flush().map_err(io_error)
    }
}

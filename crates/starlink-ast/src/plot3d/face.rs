// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The 2-D graphics a Plot3D's inner Plots and Plot part draw through,
//! each passing what it is given on to the Plot3D's 3-D graphics.
// C: plot3d.c registers its Plot3D* callbacks (Plot3DLine 4631 ...
// Plot3DTxExt 5199) on each inner Plot with Set3DGrf (5675), which stores
// the plane, the constant coordinate (Gcon) and the RootCorner in the Plot's
// Grf context KeyMap, and registers Attr3D (1467) alone on the Plot part.
// FaceGrf is the first, holding what the KeyMap holds; PartGrf the second.

use super::{Plane, Plot3D, RootCorner};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::grf::{Grf, Grf3d, GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox};

use super::Limit;

/// The face of a Plot3D's graphics box that one inner Plot draws on, as a
/// 2-D graphics system: each 2-D position is drawn at the face's constant
/// coordinate on the third graphics axis, and text and markers lie in the
/// face, facing out of the box at the root corner.
pub(crate) struct FaceGrf<'a> {
    grf: &'a mut dyn Grf3d,
    plane: Plane,
    gcon: f64,
    corner: RootCorner,
}

impl Plot3D {
    /// The graphics of the face `plane`'s Plot draws on, drawing through
    /// `grf`.
    // C: the Gcon that ChangeRootCorner (plot3d.c:1880) stores in each
    // Plot's Grf context: YZ gbox[x bit ? 3 : 0], XZ gbox[y bit ? 4 : 1], XY
    // gbox[z bit ? 5 : 2]. Worked out here from the box and the root corner
    // rather than stored, since the Gcon C stores on loading a dump cannot be
    // relied on (c-library-quirks.md, "A Plot3D read from a dump has no
    // graphics box").
    pub(crate) fn face_grf<'a>(&self, plane: Plane, grf: &'a mut dyn Grf3d) -> FaceGrf<'a> {
        self.face_grf_at(plane, self.root_corner(), grf)
    }

    /// The graphics of the face `plane`'s Plot draws on for the root corner
    /// `corner`, drawing through `grf`.
    // C: ChangeRootCorner stores the new corner and its Gcon in each Plot's
    // Grf context before it reads the Plots' default edges, while the
    // Plot3D's RootCorner still holds the old corner.
    pub(crate) fn face_grf_at<'a>(
        &self,
        plane: Plane,
        corner: RootCorner,
        grf: &'a mut dyn Grf3d,
    ) -> FaceGrf<'a> {
        let upper = |l: Limit| l == Limit::Upper;
        let gcon = match plane {
            Plane::Yz => self.gbox[if upper(corner.x) { 3 } else { 0 }],
            Plane::Xz => self.gbox[if upper(corner.y) { 4 } else { 1 }],
            Plane::Xy => self.gbox[if upper(corner.z) { 5 } else { 2 }],
        };
        FaceGrf {
            grf,
            plane,
            gcon,
            corner,
        }
    }
}

impl FaceGrf<'_> {
    /// The 3-D points of the 2-D points `(x, y)` on the face.
    fn points(&self, x: &[f32], y: &[f32]) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let c = vec![self.gcon as f32; x.len()];
        match self.plane {
            Plane::Xy => (x.to_vec(), y.to_vec(), c),
            Plane::Xz => (x.to_vec(), c, y.to_vec()),
            Plane::Yz => (c, x.to_vec(), y.to_vec()),
        }
    }

    /// The 3-D point of the 2-D point `(x, y)` on the face.
    fn point(&self, x: f32, y: f32) -> [f32; 3] {
        let c = self.gcon as f32;
        match self.plane {
            Plane::Xy => [x, y, c],
            Plane::Xz => [x, c, y],
            Plane::Yz => [c, x, y],
        }
    }

    /// The 3-D vector of the 2-D vector `(ux, uy)` in the face.
    fn vector(&self, [ux, uy]: [f32; 2]) -> [f32; 3] {
        match self.plane {
            Plane::Xy => [ux, uy, 0.0],
            Plane::Xz => [ux, 0.0, uy],
            Plane::Yz => [0.0, ux, uy],
        }
    }

    /// The normal of the face, pointing out of the box on the root corner's
    /// side when the corner is at the upper limit of the face's constant
    /// axis, and the other way when it is at the lower.
    // C: ( rc & 4 ) ? 1 : -1 and its like in Plot3DMark, Plot3DText and
    // Plot3DTxExt.
    fn norm(&self) -> [f32; 3] {
        let sign = |l: Limit| if l == Limit::Upper { 1.0 } else { -1.0 };
        match self.plane {
            Plane::Xy => [0.0, 0.0, sign(self.corner.z)],
            Plane::Xz => [0.0, sign(self.corner.y), 0.0],
            Plane::Yz => [sign(self.corner.x), 0.0, 0.0],
        }
    }
}

impl Grf for FaceGrf<'_> {
    // C: Plot3DLine (plot3d.c:4631).
    fn line(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        let (x3, y3, z3) = self.points(x, y);
        self.grf.line(&x3, &y3, &z3)
    }

    // C: Plot3DMark (plot3d.c:4766).
    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        let (x3, y3, z3) = self.points(x, y);
        let norm = self.norm();
        self.grf.mark(&x3, &y3, &z3, marker, norm)
    }

    // C: Plot3DText (plot3d.c:5046). The up vector is the Plot's, unchanged,
    // so on a mirrored face its x component points the other way on the
    // screen (c-library-quirks.md, "A Plot3D draws the side labels of a
    // mirrored face over their tick labels").
    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<()> {
        let (reference, up, norm) = (self.point(x, y), self.vector(up), self.norm());
        self.grf.text(text, reference, just, up, norm)
    }

    // C: Plot3DTxExt (plot3d.c:5199): the box's corners on the face's two
    // axes, in the order the 3-D graphics gives them; the baseline end is
    // not passed back.
    fn text_extent(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<TextBox> {
        let (reference, up, norm) = (self.point(x, y), self.vector(up), self.norm());
        let b = self.grf.text_extent(text, reference, just, up, norm)?;
        Ok(match self.plane {
            Plane::Xy => TextBox { x: b.x, y: b.y },
            Plane::Xz => TextBox { x: b.x, y: b.z },
            Plane::Yz => TextBox { x: b.y, y: b.z },
        })
    }

    // C: Plot3DQch (plot3d.c:4922): the one height for both.
    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        let ch = self.grf.char_height()?;
        Ok([ch, ch])
    }

    // C: Plot3DScales (plot3d.c:5001): every axis is equally scaled, and
    // none reversed, even on a mirrored face (c-library-quirks.md, as for
    // `text`).
    fn scales(&mut self) -> AstResult<[f32; 2]> {
        Ok([1.0, 1.0])
    }

    // C: Plot3DAttr (plot3d.c:4413).
    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        self.grf.attr(attr, value, prim)
    }

    // C: Plot3DCap (plot3d.c:4488): scales are answered here, and every 3-D
    // graphics system is taken to justify text at its bottom.
    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        match cap {
            GrfCap::Scales | GrfCap::MJust => true,
            _ => self.grf.cap(cap, value),
        }
    }

    // C: Plot3DFlush (plot3d.c:4570).
    fn flush(&mut self) -> AstResult<()> {
        self.grf.flush()
    }
}

/// The graphics of a Plot3D's Plot part, which sets and restores the styles
/// of what the Plot3D draws itself and draws nothing.
// C: Attr3D (plot3d.c:1467), the only callback registered on the Plot part.
pub(crate) struct PartGrf<'a>(pub(crate) &'a mut dyn Grf3d);

impl PartGrf<'_> {
    fn refuse<T>(method: &str) -> AstResult<T> {
        Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "{method}(Plot3D): The Plot part of a Plot3D draws nothing (internal AST \
                 programming error)."
            ),
        ))
    }
}

impl Grf for PartGrf<'_> {
    fn line(&mut self, _x: &[f32], _y: &[f32]) -> AstResult<()> {
        Self::refuse("astGLine")
    }

    fn mark(&mut self, _x: &[f32], _y: &[f32], _marker: i32) -> AstResult<()> {
        Self::refuse("astGMark")
    }

    fn text(
        &mut self,
        _text: &str,
        _x: f32,
        _y: f32,
        _just: Justification,
        _up: [f32; 2],
    ) -> AstResult<()> {
        Self::refuse("astGText")
    }

    fn text_extent(
        &mut self,
        _text: &str,
        _x: f32,
        _y: f32,
        _just: Justification,
        _up: [f32; 2],
    ) -> AstResult<TextBox> {
        Self::refuse("astGTxExt")
    }

    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        Self::refuse("astGQch")
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        Self::refuse("astGScales")
    }

    // C: Attr3D (plot3d.c:1467).
    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        self.0.attr(attr, value, prim)
    }

    // A capability query cannot report an error: the Plot part has none.
    fn cap(&mut self, _cap: GrfCap, _value: i32) -> bool {
        false
    }

    fn begin_buffer(&mut self) -> AstResult<()> {
        Self::refuse("astGBBuf")
    }

    fn end_buffer(&mut self) -> AstResult<()> {
        Self::refuse("astGEBuf")
    }

    fn flush(&mut self) -> AstResult<()> {
        Self::refuse("astGFlush")
    }
}

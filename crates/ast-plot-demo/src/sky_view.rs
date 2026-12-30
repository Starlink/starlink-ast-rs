// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The view of the STC-S sky picture: a zoom about the pointer and a pan,
//! applied to the painted shapes point by point.
//!
//! The map scales positions about the panel center and then shifts them by
//! the pan; widths, radii and glyph sizes are left alone, so lines keep their
//! weight and text keeps its size at every zoom.

use eframe::egui::epaint::{Mesh, Shape};
use eframe::egui::{Pos2, Rect, Vec2, emath::TSTransform};
use std::sync::Arc;

/// The factor one step of scroll zooms by.
pub const ZOOM_STEP: f32 = 1.1;
/// Points of scroll per zoom step.
pub const POINTS_PER_ZOOM_STEP: f32 = 50.0;
/// The smallest and largest zoom factor.
pub const ZOOM_RANGE: (f32, f32) = (1.0, 50.0);

/// The zoom factor and pan of the sky picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyView {
    /// The magnification, within [`ZOOM_RANGE`].
    pub zoom: f32,
    /// The shift of the zoomed picture, in points.
    pub pan: Vec2,
}

impl Default for SkyView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

/// `view` with the pan limited so the zoomed picture still covers `panel`.
fn clamped(view: SkyView, panel: Rect) -> SkyView {
    let limit = ((view.zoom - 1.0) * panel.size() / 2.0).max(Vec2::ZERO);
    SkyView {
        zoom: view.zoom,
        pan: Vec2::new(
            view.pan.x.clamp(-limit.x, limit.x),
            view.pan.y.clamp(-limit.y, limit.y),
        ),
    }
}

/// `view` after `scroll` points of wheel (positive zooms in) with the picture
/// point under `pointer` held fixed.
pub fn zoomed(view: SkyView, scroll: f32, pointer: Pos2, panel: Rect) -> SkyView {
    let zoom = (view.zoom * ZOOM_STEP.powf(scroll / POINTS_PER_ZOOM_STEP))
        .clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
    // The picture point under the pointer maps to the pointer at both zooms.
    let offset = pointer - panel.center();
    let pan = offset - (zoom / view.zoom) * (offset - view.pan);
    clamped(SkyView { zoom, pan }, panel)
}

/// `view` after a drag of `delta` points, kept within the picture's edge.
pub fn panned(view: SkyView, delta: Vec2, panel: Rect) -> SkyView {
    clamped(
        SkyView {
            zoom: view.zoom,
            pan: view.pan + delta,
        },
        panel,
    )
}

/// The position `p` of the unzoomed picture, centered on `center`, as seen
/// through `view`.
pub fn map_pos(view: SkyView, center: Pos2, p: Pos2) -> Pos2 {
    center + view.zoom * (p - center) + view.pan
}

/// `shape` with every position moved through [`map_pos`]; widths, radii and
/// glyph sizes are unchanged.
pub fn map_shape(view: SkyView, center: Pos2, shape: &Shape) -> Shape {
    let m = |p: Pos2| map_pos(view, center, p);
    // No wildcard arm: a new `Shape` variant must fail to compile here
    // rather than paint unmapped.
    match shape {
        Shape::Noop => Shape::Noop,
        Shape::Vec(shapes) => {
            Shape::Vec(shapes.iter().map(|s| map_shape(view, center, s)).collect())
        }
        Shape::Circle(c) => {
            let mut c = *c;
            c.center = m(c.center);
            Shape::Circle(c)
        }
        Shape::Ellipse(e) => {
            let mut e = *e;
            e.center = m(e.center);
            Shape::Ellipse(e)
        }
        Shape::LineSegment { points, stroke } => Shape::LineSegment {
            points: points.map(m),
            stroke: *stroke,
        },
        Shape::Path(p) => {
            let mut p = p.clone();
            for q in &mut p.points {
                *q = m(*q);
            }
            Shape::Path(p)
        }
        Shape::Rect(r) => {
            let mut r = r.clone();
            r.rect = Rect::from_min_max(m(r.rect.min), m(r.rect.max));
            Shape::Rect(r)
        }
        Shape::Text(t) => {
            let mut t = t.clone();
            t.pos = m(t.pos);
            Shape::Text(t)
        }
        Shape::Mesh(mesh) => {
            let mut new: Mesh = (**mesh).clone();
            for v in &mut new.vertices {
                v.pos = m(v.pos);
            }
            Shape::Mesh(Arc::new(new))
        }
        Shape::QuadraticBezier(b) => {
            let mut b = b.clone();
            b.points = b.points.map(m);
            Shape::QuadraticBezier(b)
        }
        Shape::CubicBezier(b) => {
            let mut b = b.clone();
            b.points = b.points.map(m);
            Shape::CubicBezier(b)
        }
        Shape::Callback(cb) => {
            let mut cb = cb.clone();
            cb.rect = Rect::from_min_max(m(cb.rect.min), m(cb.rect.max));
            Shape::Callback(cb)
        }
        Shape::Band(band) => {
            let mut b = band.clone();
            // A band's points are turned about the origin, which its own
            // transform allows for; it scales the stroke too.
            b.transform(TSTransform::new(m(Pos2::ZERO).to_vec2(), view.zoom));
            b.stroke = band.stroke;
            Shape::Band(b)
        }
        Shape::Clear(rect) => Shape::Clear(Rect::from_min_max(m(rect.min), m(rect.max))),
    }
}

/// `status` with the zoom factor appended when it is not 1.
pub fn status_with_zoom(status: &str, zoom: f32) -> String {
    if zoom == 1.0 {
        status.to_owned()
    } else if status.is_empty() {
        format!("zoom {zoom:.1}×")
    } else {
        format!("{status}; zoom {zoom:.1}×")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::epaint::{BandPoint, BandShape, TextShape, Vertex};
    use eframe::egui::{Color32, FontId, Stroke, StrokeKind};

    const PANEL: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));

    #[test]
    fn a_zoom_below_one_pans_nowhere() {
        let view = SkyView {
            zoom: 0.5,
            pan: Vec2::new(3.0, 3.0),
        };
        assert_eq!(panned(view, Vec2::ZERO, PANEL).pan, Vec2::ZERO);
    }

    fn close(a: Pos2, b: Pos2) -> bool {
        (a - b).abs().max_elem() < 1e-3
    }

    #[test]
    fn a_zoom_about_a_point_keeps_it_fixed() {
        let pointer = Pos2::new(200.0, 150.0);
        let view = zoomed(SkyView::default(), 50.0, pointer, PANEL);
        assert!((view.zoom - 1.1).abs() < 1e-6);
        assert!(close(view.pan.to_pos2(), Pos2::new(20.0, 15.0)));
        assert!(close(map_pos(view, PANEL.center(), pointer), pointer));
        // A second zoom about another pointer holds the picture point that
        // was under it, which the first zoom had moved.
        let pointer = Pos2::new(700.0, 500.0);
        let center = PANEL.center();
        let under = center + (pointer - center - view.pan) / view.zoom;
        let view = zoomed(view, 50.0, pointer, PANEL);
        assert!(close(map_pos(view, center, under), pointer));
    }

    #[test]
    fn fifty_points_zoom_by_one_step_and_the_range_clamps() {
        let center = PANEL.center();
        let mut view = SkyView::default();
        for _ in 0..10 {
            view = zoomed(view, 50.0, center, PANEL);
        }
        assert!((view.zoom - 1.1f32.powi(10)).abs() < 1e-4);
        assert_eq!(view.pan, Vec2::ZERO);
        assert_eq!(zoomed(view, 50_000.0, center, PANEL).zoom, 50.0);
        assert_eq!(
            zoomed(SkyView::default(), -50.0, center, PANEL),
            SkyView::default()
        );
    }

    #[test]
    fn zooming_back_out_to_one_recenters() {
        let view = zoomed(SkyView::default(), 50.0, Pos2::ZERO, PANEL);
        assert!(close(view.pan.to_pos2(), Pos2::new(40.0, 30.0)));
        let view = zoomed(view, -100.0, PANEL.center(), PANEL);
        assert_eq!(view, SkyView::default());
    }

    #[test]
    fn a_pan_stops_at_the_picture_edge() {
        let view = SkyView {
            zoom: 2.0,
            pan: Vec2::ZERO,
        };
        let view = panned(view, Vec2::new(10_000.0, -10_000.0), PANEL);
        assert_eq!(view.pan, Vec2::new(400.0, -300.0));
        assert_eq!(
            panned(SkyView::default(), Vec2::new(10.0, 10.0), PANEL),
            SkyView::default()
        );
        let view = panned(
            SkyView {
                zoom: 2.0,
                pan: Vec2::ZERO,
            },
            Vec2::new(-5.0, 7.0),
            PANEL,
        );
        assert_eq!(view.pan, Vec2::new(-5.0, 7.0));
    }

    #[test]
    fn the_map_moves_positions_and_keeps_widths() {
        // View zoom 2, pan (10, 0), center (400, 300): p' = c + 2 (p - c) + pan.
        // (100, 100) -> (-190, -100); (500, 400) -> (610, 500); (100, 400) -> (-190, 500).
        let view = SkyView {
            zoom: 2.0,
            pan: Vec2::new(10.0, 0.0),
        };
        let center = PANEL.center();
        let (p1, p2, p3) = (
            Pos2::new(100.0, 100.0),
            Pos2::new(500.0, 400.0),
            Pos2::new(100.0, 400.0),
        );
        let stroke = Stroke::new(1.5_f32, Color32::RED);
        let expect = |p: Pos2| map_pos(view, center, p);
        assert_eq!(expect(p1), Pos2::new(-190.0, -100.0));
        assert_eq!(expect(p2), Pos2::new(610.0, 500.0));
        assert_eq!(expect(p3), Pos2::new(-190.0, 500.0));

        let Shape::LineSegment { points, stroke: s } =
            map_shape(view, center, &Shape::line_segment([p1, p2], stroke))
        else {
            panic!("not a line segment");
        };
        assert_eq!(points, [expect(p1), expect(p2)]);
        assert_eq!(s.width, 1.5);

        let Shape::Circle(c) = map_shape(view, center, &Shape::circle_stroke(p1, 3.0, stroke))
        else {
            panic!("not a circle");
        };
        assert_eq!(c.center, expect(p1));
        assert_eq!(c.radius, 3.0);

        let Shape::Path(p) = map_shape(view, center, &Shape::closed_line(vec![p1, p2, p3], stroke))
        else {
            panic!("not a path");
        };
        assert_eq!(p.points, vec![expect(p1), expect(p2), expect(p3)]);
        assert!(p.closed);
        assert_eq!(p.stroke.width, 1.5);

        let rect = Shape::rect_stroke(Rect::from_min_max(p1, p2), 0.0, stroke, StrokeKind::Outside);
        let Shape::Rect(before) = &rect else {
            unreachable!()
        };
        let Shape::Rect(r) = map_shape(view, center, &rect) else {
            panic!("not a rect");
        };
        assert_eq!(r.rect, Rect::from_min_max(expect(p1), expect(p2)));
        assert_eq!(r.stroke.width, 1.5);
        assert_eq!(r.corner_radius, before.corner_radius);

        let mut mesh = Mesh::default();
        for p in [p1, p2, p3] {
            mesh.vertices.push(Vertex {
                pos: p,
                uv: eframe::egui::epaint::WHITE_UV,
                color: Color32::BLUE,
            });
        }
        mesh.add_triangle(0, 1, 2);
        let Shape::Mesh(m) = map_shape(view, center, &Shape::mesh(mesh)) else {
            panic!("not a mesh");
        };
        let positions: Vec<Pos2> = m.vertices.iter().map(|v| v.pos).collect();
        assert_eq!(positions, vec![expect(p1), expect(p2), expect(p3)]);
        assert_eq!(m.indices, vec![0, 1, 2]);

        let galley = crate::test_support::run(|ctx| {
            ctx.fonts_mut(|f| f.layout_no_wrap("Dec".to_owned(), FontId::default(), Color32::WHITE))
        });
        let text = Shape::Text(TextShape::new(p1, galley.clone(), Color32::WHITE));
        let Shape::Text(t) = map_shape(view, center, &text) else {
            panic!("not text");
        };
        assert_eq!(t.pos, expect(p1));
        assert!(Arc::ptr_eq(&t.galley, &galley));

        let dashes = Shape::dashed_line(&[p1, p2], stroke, 4.0, 2.0);
        let n = dashes.len();
        let Shape::Vec(v) = map_shape(view, center, &Shape::Vec(dashes)) else {
            panic!("not a vec");
        };
        assert_eq!(v.len(), n);
        let Shape::LineSegment { points, .. } = &v[0] else {
            panic!("not a line segment");
        };
        assert!(close(points[0], expect(p1)));

        let band = BandShape {
            points: vec![BandPoint::new(p1.x, p1.y..=p3.y)],
            fill: Color32::BLUE,
            stroke,
            stroke_kind: StrokeKind::Middle,
            angle: 0.0,
        };
        let Shape::Band(b) = map_shape(view, center, &Shape::Band(band)) else {
            panic!("not a band");
        };
        let point = &b.points[0];
        assert_eq!(Pos2::new(point.x, point.y.min), expect(p1));
        assert_eq!(Pos2::new(point.x, point.y.max), expect(p3));
        assert_eq!(b.stroke.width, 1.5);

        let clear = Shape::Clear(Rect::from_min_max(p1, p2));
        let Shape::Clear(rect) = map_shape(view, center, &clear) else {
            panic!("not a cleared rect");
        };
        assert_eq!(rect, Rect::from_min_max(expect(p1), expect(p2)));

        assert!(matches!(map_shape(view, center, &Shape::Noop), Shape::Noop));
    }

    #[test]
    fn the_status_names_the_zoom_when_it_is_not_one() {
        assert_eq!(status_with_zoom("Order 8: 1 cell", 1.0), "Order 8: 1 cell");
        assert_eq!(
            status_with_zoom("Order 8: 1 cell", 2.0),
            "Order 8: 1 cell; zoom 2.0×"
        );
        assert_eq!(status_with_zoom("", 2.0), "zoom 2.0×");
        assert_eq!(status_with_zoom("", 1.1f32.powi(10)), "zoom 2.6×");
        assert_eq!(status_with_zoom("", 1.0), "");
    }
}

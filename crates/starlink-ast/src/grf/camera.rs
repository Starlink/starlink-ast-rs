// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The camera that projects 3-D world coordinates onto a 2-D screen, and
//! the window of that screen mapped onto a page.
//!
//! A [`Camera`] looks from an eye position towards a target, with an up
//! vector fixing which way is up on the screen.
//! With a non-zero screen distance it is a perspective camera, projecting
//! onto a plane that distance from the eye; with a screen distance of zero it
//! is orthographic.
//! A [`Window`] is the rectangle of projected screen coordinates that is
//! mapped onto the page, and is separate from the camera: changing the camera
//! leaves the window as it is until it is fitted again.
// C: the camera of grf3d_log.c (the Camera struct, astGrf3DLogSetCamera,
// transform, astGrf3DLogFitWindow and astGrf3DLogAutoCamera), itself ported
// from grf3d_plplot.c. Every local C declares `float` is `f32` here and every
// `double` an `f64`, in C's order of operations, with C's implicit
// conversions written as casts.

use super::model3d::{DEFAULT_CHR_HT, dot_product, vector_norm, vector_product, vector_sub};
use crate::error::{AstError, AstResult, ErrorCode};

/// A camera projecting 3-D world coordinates onto a 2-D screen.
///
/// The screen's axes are the camera's horizontal and up directions; a point
/// at the target projects to the screen origin.
/// A perspective camera projects a point behind the eye mirrored through
/// the eye, as a pinhole does, and cannot project a point in the plane
/// through the eye perpendicular to the line of sight.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Camera {
    eye: [f32; 3],
    target: [f32; 3],
    // The computed v axis, perpendicular to the line of sight.
    up: [f32; 3],
    // Unit vectors along the u, v and w axes of the camera in world
    // coordinates: C's w2c_matrix, row by row.
    axes: [[f32; 3]; 3],
    screen: f32,
}

impl Camera {
    /// A camera at `eye` looking at `target`, with `up` the direction in the
    /// world that appears up on the screen, and `screen` the distance from
    /// the eye to the screen, zero for an orthographic camera.
    ///
    /// `up` need not be perpendicular to the line of sight; the camera's up
    /// direction is its component perpendicular to it.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Grfer` when `eye` and `target` coincide, or `up` has
    ///   zero length or is parallel to the line of sight.
    // C: astGrf3DLogSetCamera (grf3d_log.c:264). C carries on after a
    // failed normalization and returns 0 at the end; the port returns the
    // error there.
    pub fn new(eye: [f32; 3], target: [f32; 3], up: [f32; 3], screen: f32) -> AstResult<Camera> {
        let mut result = true;

        // The "w" axis points from the eye to the target.
        let mut w = vector_sub(target, eye);
        if !vector_norm(&mut w) {
            result = false;
        }

        // The "v" axis is in the plane of "w" and the up vector: the normal
        // to that plane (temporarily in "u"), then the vector normal to both
        // it and "w".
        let u = vector_product(w, up);
        let mut v = vector_product(u, w);
        if !vector_norm(&mut v) {
            result = false;
        }

        // The "u" axis is perpendicular to both.
        let mut u = vector_product(v, w);
        if !vector_norm(&mut u) {
            result = false;
        }

        if !result {
            return Err(AstError::new(
                ErrorCode::Grfer,
                "Camera: the eye, target and up vector do not define a view.",
            ));
        }
        Ok(Camera {
            eye,
            target,
            up: v,
            axes: [u, v, w],
            screen,
        })
    }

    /// A perspective camera that views the box from `lbnd` to `ubnd` from
    /// slightly off one corner, with the world z axis up, and the window
    /// fitted to the box.
    ///
    /// The camera looks at the center of the box from seven times the box's
    /// size away, towards its upper x, y and z corner, with the screen
    /// through the center of the box.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Grfer` when the box does not define a view (it has no
    ///   extent), or does not project onto a window with an area.
    // C: astGrf3DLogAutoCamera (grf3d_log.c:423).
    pub fn auto(lbnd: [f32; 3], ubnd: [f32; 3]) -> AstResult<(Camera, Window)> {
        // Look at the middle of the volume: the sum in float, the product
        // in double.
        let mut target = [0.0f32; 3];
        for i in 0..3 {
            target[i] = (0.5 * f64::from(lbnd[i] + ubnd[i])) as f32;
        }

        // From slightly off a corner view...
        let mut eye = [
            (0.85 * f64::from(ubnd[0]) + 0.15 * f64::from(lbnd[0])) as f32,
            (0.75 * f64::from(ubnd[1]) + 0.25 * f64::from(lbnd[1])) as f32,
            (0.75 * f64::from(ubnd[2]) + 0.25 * f64::from(lbnd[2])) as f32,
        ];

        // ...seven times the size of the box away from its center, in
        // float (C's integer 7 converts to float).
        for i in 0..3 {
            eye[i] = 7.0f32 * (eye[i] - target[i]) + target[i];
        }

        // With the Z axis up.
        let up = [0.0f32, 0.0, 1.0];

        // The screen passes through the center of the box.
        let dx = eye[0] - target[0];
        let dy = eye[1] - target[1];
        let dz = eye[2] - target[2];
        let screen = (dx * dx + dy * dy + dz * dz).sqrt();

        let camera = Camera::new(eye, target, up, screen)?;
        match Window::fit(&camera, lbnd, ubnd) {
            Some(window) => Ok((camera, window)),
            None => Err(AstError::new(
                ErrorCode::Grfer,
                "Camera: the box does not project onto a window.",
            )),
        }
    }

    /// The screen coordinates of the world position `p`, or `None` when a
    /// perspective camera cannot project it because it lies in the plane
    /// through the eye perpendicular to the line of sight.
    ///
    /// The first screen coordinate increases to the right of the screen and
    /// the second up it.
    // C: transform (grf3d_log.c:304) for one position, with the result
    // tested as C's Projectable tests it.
    pub fn project(&self, p: [f32; 3]) -> Option<[f32; 2]> {
        let [h, r] = self.transform(p);
        projectable(h, r).then_some([h, r])
    }

    // C: transform (grf3d_log.c:304) for one position. A position in the
    // plane of the eye has no perspective projection and is flagged with
    // FLT_MAX.
    fn transform(&self, p: [f32; 3]) -> [f32; 2] {
        // Offset from the position to the eye.
        let d = vector_sub(p, self.eye);

        // The same vector in the (u,v,w) system.
        let u = dot_product(self.axes[0], d);
        let v = dot_product(self.axes[1], d);
        let w = dot_product(self.axes[2], d);

        // Screen coordinates by a tangent plane or an orthographic
        // projection.
        if self.screen != 0.0 {
            if w != 0.0 {
                let f = self.screen / w;
                [-f * u, f * v]
            } else {
                [f32::MAX, f32::MAX]
            }
        } else {
            [-u, v]
        }
    }

    /// The position of the eye in world coordinates.
    pub fn eye(&self) -> [f32; 3] {
        self.eye
    }

    /// The position the camera looks at in world coordinates.
    pub fn target(&self) -> [f32; 3] {
        self.target
    }

    /// The unit vector, in world coordinates, that appears up on the
    /// screen: the component of the up vector the camera was given that is
    /// perpendicular to the line of sight.
    pub fn up(&self) -> [f32; 3] {
        self.up
    }

    /// The distance from the eye to the screen, zero for an orthographic
    /// camera.
    pub fn screen_distance(&self) -> f32 {
        self.screen
    }

    /// Whether the camera projects in perspective (its screen distance is
    /// not zero) rather than orthographically.
    pub fn is_perspective(&self) -> bool {
        self.screen != 0.0
    }
}

// C: Projectable (grf3d_log.c:475).
fn projectable(h: f32, r: f32) -> bool {
    h != f32::MAX && r != f32::MAX
}

/// The rectangle of screen coordinates mapped onto the page: `x1` to `x2`
/// across it from left to right, and `y1` to `y2` up it from bottom to top.
///
/// The default is the unit square.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Window {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Default for Window {
    // C: the initial win_x1 .. win_y2 statics (grf3d_log.c:115).
    fn default() -> Self {
        Window {
            x1: 0.0,
            x2: 1.0,
            y1: 0.0,
            y2: 1.0,
        }
    }
}

impl Window {
    /// The window that holds the projections of the corners of the box from
    /// `lbnd` to `ubnd` seen by `camera`, with a margin of 5% of its width
    /// and height on each side, or `None` when the corners the camera can
    /// project do not span an area.
    // C: astGrf3DLogFitWindow (grf3d_log.c:352).
    pub fn fit(camera: &Camera, lbnd: [f32; 3], ubnd: [f32; 3]) -> Option<Window> {
        // The corners of the volume, in C's order.
        let x = [
            ubnd[0], ubnd[0], lbnd[0], lbnd[0], ubnd[0], ubnd[0], lbnd[0], lbnd[0],
        ];
        let y = [
            lbnd[1], ubnd[1], ubnd[1], lbnd[1], lbnd[1], ubnd[1], ubnd[1], lbnd[1],
        ];
        let z = [
            lbnd[2], lbnd[2], lbnd[2], lbnd[2], ubnd[2], ubnd[2], ubnd[2], ubnd[2],
        ];

        // The bounds of the projected volume.
        let mut hlo = f32::MAX;
        let mut hhi = -f32::MAX;
        let mut rlo = f32::MAX;
        let mut rhi = -f32::MAX;
        for i in 0..8 {
            let [h, r] = camera.transform([x[i], y[i], z[i]]);
            if !projectable(h, r) {
                continue;
            }
            if h < hlo {
                hlo = h;
            }
            if h > hhi {
                hhi = h;
            }
            if r < rlo {
                rlo = r;
            }
            if r > rhi {
                rhi = r;
            }
        }

        // Extended by 5% at each end: the difference in float, the product
        // in double stored to float.
        let dx = (0.05 * f64::from(hhi - hlo)) as f32;
        hhi += dx;
        hlo -= dx;

        let dy = (0.05 * f64::from(rhi - rlo)) as f32;
        rhi += dy;
        rlo -= dy;

        // A box with area becomes the window mapped onto the page.
        if rlo < rhi && hlo < hhi {
            Some(Window {
                x1: hlo,
                x2: hhi,
                y1: rlo,
                y2: rhi,
            })
        } else {
            None
        }
    }

    /// The window with each range multiplied by `factor` about its own
    /// center, so a factor above one shows more of the screen and a factor
    /// below one shows less.
    ///
    /// This is how an orthographic view zooms, since the distance of an
    /// orthographic camera does not change its picture.
    #[must_use]
    pub fn scaled(&self, factor: f32) -> Window {
        let cx = 0.5 * (self.x1 + self.x2);
        let cy = 0.5 * (self.y1 + self.y2);
        let hx = 0.5 * factor * (self.x2 - self.x1);
        let hy = 0.5 * factor * (self.y2 - self.y1);
        Window {
            x1: cx - hx,
            x2: cx + hx,
            y1: cy - hy,
            y2: cy + hy,
        }
    }

    /// The screen coordinate at the left edge of the page.
    pub fn x1(&self) -> f32 {
        self.x1
    }

    /// The screen coordinate at the right edge of the page.
    pub fn x2(&self) -> f32 {
        self.x2
    }

    /// The screen coordinate at the bottom edge of the page.
    pub fn y1(&self) -> f32 {
        self.y1
    }

    /// The screen coordinate at the top edge of the page.
    pub fn y2(&self) -> f32 {
        self.y2
    }
}

/// The smallest distance an [`Orbit`] keeps from its center.
const MIN_ORBIT_DISTANCE: f32 = 1.0e-3;

/// The largest elevation, in degrees, an [`Orbit`] allows: at 90 degrees the
/// line of sight is parallel to the vertical axis and the camera has no up
/// direction.
const MAX_ORBIT_ELEVATION: f32 = 89.0;

/// The fraction of the window's height a character of text size 1 takes at
/// [`legible_scale`]: that of the projector's nominal character, 4 mm on a
/// 200 mm page.
const LEGIBLE_CHARACTER_FRACTION: f64 = 0.02;

/// The scale, in millimeters per world unit, at which a character of text
/// size 1 is a fiftieth of the height of `window`, for recording a scene
/// shown in an interactive view.
///
/// A [`SceneGrf3d`](super::SceneGrf3d) records at 200 mm per world unit by
/// default, the scale of the C library's reference output, at which text on
/// a plot a few world units across is a few pixels high.
/// At this scale a character seen face on through `window`, at the depth of
/// the camera's target, is the projector's nominal size, text size 1, so the
/// backend draws it at its own nominal font, as it draws a 2-D plot's text,
/// and text drawn with
/// [`ProjectOptions::screen_aligned_text`](super::ProjectOptions::screen_aligned_text)
/// is legible and fits the layout the plot made for it.
///
/// This is a convenience for interactive viewers, not a port of anything in
/// the C library.
pub fn legible_scale(window: &Window) -> f64 {
    DEFAULT_CHR_HT / (LEGIBLE_CHARACTER_FRACTION * f64::from(window.y2() - window.y1()))
}

/// A viewpoint described by its angles and distance about the center of a
/// box, which turns into a [`Camera`] looking at that center with the world's
/// +z axis up.
///
/// The azimuth is in degrees about +z, measured from +x towards +y; the
/// elevation is in degrees above the x-y plane.
/// A perspective orbit projects onto a screen as far from the eye as the
/// center is; an orthographic one has a screen distance of zero.
///
/// This is a convenience model for interactive viewers, computed in `f32`
/// with the standard library's trigonometry, not a port of anything in the C
/// library.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Orbit {
    azimuth: f32,
    elevation: f32,
    distance: f32,
    perspective: bool,
}

impl Orbit {
    /// The orbit of the camera [`Camera::auto`] chooses for the box from
    /// `lbnd` to `ubnd`, with the window it fits and the center of the box.
    ///
    /// # Errors
    ///
    /// The errors of [`Camera::auto`].
    pub fn auto(lbnd: [f32; 3], ubnd: [f32; 3]) -> AstResult<(Orbit, Window, [f32; 3])> {
        let (camera, window) = Camera::auto(lbnd, ubnd)?;
        let center = [
            0.5 * (lbnd[0] + ubnd[0]),
            0.5 * (lbnd[1] + ubnd[1]),
            0.5 * (lbnd[2] + ubnd[2]),
        ];
        Ok((Orbit::from_camera(&camera, center), window, center))
    }

    /// The orbit about `center` that puts the eye where `camera`'s is.
    ///
    /// The camera's up direction and target are not part of an orbit; the
    /// orbit is perspective when the camera's screen distance is not zero.
    /// Angles and distance are clamped as the setters clamp them.
    pub fn from_camera(camera: &Camera, center: [f32; 3]) -> Orbit {
        let eye = camera.eye();
        let d = [eye[0] - center[0], eye[1] - center[1], eye[2] - center[2]];
        let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let elevation = if distance > 0.0 {
            (d[2] / distance).clamp(-1.0, 1.0).asin().to_degrees()
        } else {
            0.0
        };
        Orbit {
            azimuth: d[1].atan2(d[0]).to_degrees(),
            elevation: 0.0,
            distance: MIN_ORBIT_DISTANCE,
            perspective: camera.screen_distance() != 0.0,
        }
        .with_elevation(elevation)
        .with_distance(distance)
    }

    /// The camera at this orbit's position looking at `center` with +z up.
    ///
    /// # Errors
    ///
    /// The errors of [`Camera::new`]; none arise for an orbit built through
    /// its setters about a finite `center`, since the setters keep the angles
    /// and distance finite and the elevation off the vertical.
    pub fn camera(&self, center: [f32; 3]) -> AstResult<Camera> {
        let (sin_az, cos_az) = self.azimuth.to_radians().sin_cos();
        let (sin_el, cos_el) = self.elevation.to_radians().sin_cos();
        let eye = [
            center[0] + self.distance * cos_el * cos_az,
            center[1] + self.distance * cos_el * sin_az,
            center[2] + self.distance * sin_el,
        ];
        let screen = if self.perspective { self.distance } else { 0.0 };
        Camera::new(eye, center, [0.0, 0.0, 1.0], screen)
    }

    /// The azimuth in degrees.
    pub fn azimuth(&self) -> f32 {
        self.azimuth
    }

    /// The elevation in degrees, within -89 to 89.
    pub fn elevation(&self) -> f32 {
        self.elevation
    }

    /// The distance from the center, always positive.
    pub fn distance(&self) -> f32 {
        self.distance
    }

    /// Whether the orbit's camera is a perspective one.
    pub fn is_perspective(&self) -> bool {
        self.perspective
    }

    /// The orbit with azimuth `degrees`, kept as given when it is finite:
    /// the azimuth is an angle, so any finite value is a valid viewpoint.
    /// A value that is not finite leaves the azimuth unchanged.
    #[must_use]
    pub fn with_azimuth(mut self, degrees: f32) -> Orbit {
        if degrees.is_finite() {
            self.azimuth = degrees;
        }
        self
    }

    /// The orbit with elevation `degrees`, clamped to -89 to 89 so the line
    /// of sight is never parallel to the vertical axis.
    /// A value that is not finite leaves the elevation unchanged.
    #[must_use]
    pub fn with_elevation(mut self, degrees: f32) -> Orbit {
        if degrees.is_finite() {
            self.elevation = degrees.clamp(-MAX_ORBIT_ELEVATION, MAX_ORBIT_ELEVATION);
        }
        self
    }

    /// The orbit with distance `distance`, raised to a small positive
    /// minimum when it is smaller.
    /// A value that is not finite leaves the distance unchanged.
    #[must_use]
    pub fn with_distance(mut self, distance: f32) -> Orbit {
        if distance.is_finite() {
            self.distance = distance.max(MIN_ORBIT_DISTANCE);
        }
        self
    }

    /// The orbit, perspective or orthographic.
    #[must_use]
    pub fn with_perspective(mut self, perspective: bool) -> Orbit {
        self.perspective = perspective;
        self
    }
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The text model and attribute table the 3-D backends share.
//!
//! Text is measured in its own plane: characters are 4 mm high at a text
//! size of 1, each 0.6 times its height wide, with the descender and padding
//! of the 2-D page, laid along the text's baseline and up directions and
//! converted to world units by a scale in millimeters per world unit.
// C: grf3d_log.c, the helpers its astG3DTxExt, astG3DQch and astG3DAttr
// use. The arithmetic mixes float and double as the C does: every local C
// declares `float` is `f32` here, every `double` an `f64`, in C's order of
// operations.

use super::{GrfAttr, GrfPrimitive, Justification, TextBox3d};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};

/// The scale, in mm per world unit, of a backend that has not been given
/// one: the 200 mm page of the 2-D backends.
// C: DEFAULT_MM_PER_WORLD (grf3d_log.c:72).
pub(crate) const DEFAULT_MM_PER_WORLD: f64 = 200.0;

/// The character height, in mm, at a text size of 1.
// C: DEFAULT_CHR_HT (grf3d_log.c:73).
pub(crate) const DEFAULT_CHR_HT: f64 = 4.0;

// C: vectorProduct (grf3d_log.c:194).
pub(crate) fn vector_product(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

// C: dotProduct (grf3d_log.c:201).
pub(crate) fn dot_product(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `a` minus `b`.
// C: vectorSub (grf3d_log.c:206).
pub(crate) fn vector_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

// C: vectorModulus (grf3d_log.c:213), with sqrtf, which `f32::sqrt` matches: both are
// correctly rounded.
pub(crate) fn vector_modulus(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Normalize `a` to unit length, or return false, leaving it alone, when
/// its length is not above zero.
// C: vectorNorm (grf3d_log.c:219).
pub(crate) fn vector_norm(a: &mut [f32; 3]) -> bool {
    let d = vector_modulus(*a);
    if d > 0.0 {
        a[0] /= d;
        a[1] /= d;
        a[2] /= d;
        true
    } else {
        false
    }
}

/// The unit vectors `[tx, ty, tz]` along the axes of the text plane in
/// world coordinates: `tz` along the normal, `tx` along the baseline and
/// `ty` the up vector's projection onto the plane.
///
/// Nothing depends on a camera: the axes are never flipped to face an eye.
///
/// # Errors
///
/// - `ErrorCode::Grfer`, naming `caller`, when `norm` has zero length, or
///   `up` has zero length or is parallel to `norm`.
// C: TextAxes (grf3d_log.c:239). `ty` is formed from `tx` before `tx` is
// normalized, as C does.
pub(crate) fn text_axes(caller: &str, up: [f32; 3], norm: [f32; 3]) -> AstResult<[[f32; 3]; 3]> {
    let mut tz = norm;
    if !vector_norm(&mut tz) {
        return Err(AstError::new(
            ErrorCode::Grfer,
            format!("{caller}: Zero length normal vector supplied."),
        ));
    }

    let mut tx = vector_product(up, tz);
    let mut ty = vector_product(tz, tx);

    if !vector_norm(&mut tx) || !vector_norm(&mut ty) {
        return Err(AstError::new(
            ErrorCode::Grfer,
            format!(
                "{caller}: Zero length up-vector supplied (or the up-vector is parallel \
                 to the normal vector)."
            ),
        ));
    }
    Ok([tx, ty, tz])
}

/// The character height in mm for the text size `text_size`, a size at or
/// below zero counting as 1.
// C: ChrHtMM (grf3d_log.c:180).
pub(crate) fn chr_ht_mm(text_size: f64) -> f64 {
    let mut scale = text_size;
    if scale <= 0.0 {
        scale = 1.0;
    }
    DEFAULT_CHR_HT * scale
}

/// The box of a text as `astG3DTxExt` measures it: an empty text is an
/// all-zero box, without touching the axes, and anything else is measured by
/// [`text_box`].
// C: astG3DTxExt (grf3d_log.c:905), which returns before TextBox for an
// empty text.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_extent(
    caller: &str,
    text: &str,
    reference: [f32; 3],
    just: Justification,
    up: [f32; 3],
    norm: [f32; 3],
    text_size: f64,
    mm_per_world: f64,
) -> AstResult<TextBox3d> {
    if text.is_empty() {
        return Ok(TextBox3d {
            x: [0.0; 4],
            y: [0.0; 4],
            z: [0.0; 4],
            baseline: [0.0; 3],
        });
    }
    text_box(
        caller,
        text,
        reference,
        just,
        up,
        norm,
        text_size,
        mm_per_world,
    )
}

/// The character height in world units at a text size.
// C: astG3DQch (grf3d_log.c:780).
pub(crate) fn char_height(text_size: f64, mm_per_world: f64) -> f32 {
    (chr_ht_mm(text_size) / mm_per_world) as f32
}

/// The box of `text` drawn at `reference`, justified as `just`, in the
/// plane of `up` and `norm`, for the text size `text_size` and the scale
/// `mm_per_world`.
///
/// The width counts the bytes of `text`. Vertically only the top, middle
/// and baseline are known, so [`VJust::Bottom`](super::VJust::Bottom) is
/// measured as the middle.
///
/// # Errors
///
/// - `ErrorCode::Grfer`, naming `caller`, when `up` and `norm` do not
///   define a plane.
// C: TextBox (grf3d_log.c:806), line by line.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_box(
    caller: &str,
    text: &str,
    reference: [f32; 3],
    just: Justification,
    up: [f32; 3],
    norm: [f32; 3],
    text_size: f64,
    mm_per_world: f64,
) -> AstResult<TextBox3d> {
    // Justification: anything other than T, C or B vertically (so M) is C.
    // The typed justification has no other horizontal codes.
    let [j0, j1] = just.code();
    let lj0 = if matches!(j0, b'T' | b'C' | b'B') {
        j0
    } else {
        b'C'
    };
    let lj1 = j1;

    let [tx, ty, _tz] = text_axes(caller, up, norm)?;

    // The box in text-plane mm.
    let chr_ht: f64 = chr_ht_mm(text_size);

    let phys_hu = (1.0 * chr_ht) as f32;
    let phys_hd = (-0.2 * chr_ht) as f32;
    // C: strlen( text ) * chr_ht * 0.6, a size_t times a double.
    let phys_w = (text.len() as f64 * chr_ht * 0.6) as f32;
    let padded_w = phys_w + 0.2f32 * phys_hu;

    // The offset of the box center from the reference point, in mm along
    // the baseline and the up direction.
    let mut cx_mm = 0.0f32;
    let mut cy_mm = 0.0f32;

    if lj0 == b'B' {
        cy_mm = 0.5f32 * (phys_hu + phys_hd);
    } else if lj0 == b'T' {
        cy_mm = -0.5f32 * (phys_hu - phys_hd);
    } else if lj0 == b'C' {
        cy_mm = 0.5f32 * phys_hd;
    }

    if lj1 == b'L' {
        cx_mm = 0.5f32 * padded_w;
    } else if lj1 == b'R' {
        cx_mm = -0.5f32 * padded_w;
    }

    let half_w_mm = 0.5f32 * padded_w;
    let half_h_mm = 0.5f32 * (phys_hu - phys_hd);

    // World units per mm.
    let s = (1.0 / mm_per_world) as f32;

    // The box center in world coordinates.
    let cx = reference[0] + s * (cx_mm * tx[0] + cy_mm * ty[0]);
    let cy = reference[1] + s * (cx_mm * tx[1] + cy_mm * ty[1]);
    let cz = reference[2] + s * (cx_mm * tx[2] + cy_mm * ty[2]);

    // The corners, anticlockwise from the bottom left as seen from the
    // front of the text plane.
    let x = [
        cx - s * half_w_mm * tx[0] - s * half_h_mm * ty[0],
        cx + s * half_w_mm * tx[0] - s * half_h_mm * ty[0],
        cx + s * half_w_mm * tx[0] + s * half_h_mm * ty[0],
        cx - s * half_w_mm * tx[0] + s * half_h_mm * ty[0],
    ];
    let y = [
        cy - s * half_w_mm * tx[1] - s * half_h_mm * ty[1],
        cy + s * half_w_mm * tx[1] - s * half_h_mm * ty[1],
        cy + s * half_w_mm * tx[1] + s * half_h_mm * ty[1],
        cy - s * half_w_mm * tx[1] + s * half_h_mm * ty[1],
    ];
    let z = [
        cz - s * half_w_mm * tx[2] - s * half_h_mm * ty[2],
        cz + s * half_w_mm * tx[2] - s * half_h_mm * ty[2],
        cz + s * half_w_mm * tx[2] + s * half_h_mm * ty[2],
        cz - s * half_w_mm * tx[2] + s * half_h_mm * ty[2],
    ];

    // The left end of the baseline: the box's bottom edge is the descender
    // line, `phys_hd` below the baseline, so the baseline is
    // `cy_mm - 0.5 * (phys_hu + phys_hd)` up the text, and its left end
    // `cx_mm - half_w_mm` along it.
    let blx_mm = cx_mm - half_w_mm;
    let bly_mm = cy_mm - 0.5f32 * (phys_hu + phys_hd);

    let baseline = [
        reference[0] + s * (blx_mm * tx[0] + bly_mm * ty[0]),
        reference[1] + s * (blx_mm * tx[1] + bly_mm * ty[1]),
        reference[2] + s * (blx_mm * tx[2] + bly_mm * ty[2]),
    ];
    Ok(TextBox3d { x, y, z, baseline })
}

/// The style attributes of each primitive, all 1 at first.
// C: grf3d_log.c's attr_style .. attr_colour arrays (grf3d_log.c:122), indexed by
// primitive.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Attr3d {
    values: [[f64; 3]; 5],
}

impl Attr3d {
    /// Every attribute of every primitive at 1.
    pub(crate) fn new() -> Self {
        Self {
            values: [[1.0; 3]; 5],
        }
    }

    /// The value of `attr` for `prim`.
    pub(crate) fn get(&self, attr: GrfAttr, prim: GrfPrimitive) -> f64 {
        self.values[attr as usize][prim as usize]
    }

    /// Set `attr` of `prim` to `value` unless it is `None` or `BAD_VALUE`,
    /// returning the old value and the value stored.
    // C: astG3DAttr (grf3d_log.c:678).
    pub(crate) fn set(
        &mut self,
        attr: GrfAttr,
        value: Option<f64>,
        prim: GrfPrimitive,
    ) -> (f64, Option<f64>) {
        let slot = &mut self.values[attr as usize][prim as usize];
        let old = *slot;
        let set = value.filter(|&v| v != BAD_VALUE);
        if let Some(v) = set {
            *slot = v;
        }
        (old, set)
    }
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Port of `fitschan.c::AddColumns`: invent the CD matrix columns of the
//! grid axes that an array does not have.

#![allow(clippy::needless_range_loop)] // mirrors the C index loops

/// The weight given to a world axis associated with a missing grid axis.
// C: LOWWT in AddColumns (fitschan.c).
const LOW_WEIGHT: f64 = 0.01;

/// The celestial longitude and latitude axes of a CD matrix column.
#[derive(Debug, Clone, Copy)]
pub(super) struct SkyAxes {
    /// The index of the longitude element of a column.
    pub lon: usize,
    /// The index of the latitude element of a column.
    pub lat: usize,
}

/// Add columns to a CD matrix so that it is square and can be inverted.
///
/// Each column holds the changes in the intermediate world coordinates
/// caused by moving one pixel along a grid axis. `columns` has one item for
/// each grid axis of an array, which must be no more than the number of world
/// axes, `nout`; an item that is `None` is a grid axis to be treated as
/// missing, as are the axes past the end of `columns`. A column is invented
/// for each missing axis, and changes one world axis only, so that a reader
/// that ignores the missing axis still finds the values of the others.
///
/// The world axes changed are those that `wperm`, the grid axis with which
/// each world axis is associated, associates with the missing grid axes,
/// unless that would give a matrix close to being singular, or one in which
/// the position on a supplied grid axis is found from a world axis that hardly
/// changes along it. Gaussian elimination with complete pivoting chooses the
/// world axes, one for each supplied column, that determine the position on
/// the supplied grid axes; the new columns change the others.
///
/// World axes may have different units, so each is compared in units of its
/// pixel size, the largest change that one pixel along any supplied grid axis
/// makes. A new column makes a change of the same size. For a world axis whose
/// value is constant the change is one degree for a celestial axis, negative
/// for longitude, and otherwise 1.0, or the absolute `value` of the axis if
/// that is smaller and not zero: a larger change could lose the value to
/// rounding when the header is used. For the same reason the change is at
/// least 100 times `rnderr`, the rounding error in the axis value.
///
/// Longitude and latitude can be compared directly, so the pair is described
/// by the directions on the sky parallel and perpendicular to the supplied
/// grid axis along which a pixel is largest. If a new column changes only one
/// of the two, as for the spectrum of a long slit, the missing grid axis is
/// perpendicular to the supplied one on the sky and has the same pixel size.
///
/// Returns `None` if one of the supplied columns has no effect on the world
/// coordinates or is a combination of the others. Rounding errors may hide
/// this, so the caller should also check that the matrix can be inverted.
pub(super) fn add_columns(
    nout: usize,
    columns: &[Option<Vec<f64>>],
    sky: Option<SkyAxes>,
    wperm: &[usize],
    value: &[f64],
    rnderr: &[f64],
) -> Option<Vec<Vec<f64>>> {
    // The returned columns, and copies of the supplied ones to work on.
    let mut ret: Vec<Option<Vec<f64>>> = vec![None; nout];
    ret[..columns.len()].clone_from_slice(columns);
    let mut work: Vec<Vec<f64>> = columns.iter().flatten().cloned().collect();
    let nsup = work.len();

    if nsup < nout {
        // The size of a pixel on each world axis, zero if its value is
        // constant.
        let mut pixsize: Vec<f64> = (0..nout)
            .map(|i| {
                work.iter().fold(0.0, |big: f64, col| {
                    let val = col[i].abs();
                    if val > big { val } else { big }
                })
            })
            .collect();

        // For celestial axes, use the largest distance on the sky, and note
        // the cosine and sine of the angle from the longitude axis to that
        // direction.
        let (mut pcos, mut psin) = (1.0, 0.0);
        if let Some(SkyAxes { lon, lat }) = sky {
            let mut big = 0.0;
            for col in &work {
                let (xx, yy) = (col[lon], col[lat]);
                let val = crate::math::sqrt(xx * xx + yy * yy);
                if val > big {
                    big = val;
                    pcos = xx / val;
                    psin = yy / val;
                }
            }
            pixsize[lon] = big;
            pixsize[lat] = big;
        }

        // Put the work copies into units of pixels, with the distances moved
        // on the sky parallel and perpendicular to that direction in the
        // longitude and latitude elements.
        for col in &mut work {
            for i in 0..nout {
                if pixsize[i] > 0.0 {
                    col[i] /= pixsize[i];
                }
            }
            if let Some(SkyAxes { lon, lat }) = sky {
                let (xx, yy) = (col[lon], col[lat]);
                col[lon] = xx * pcos + yy * psin;
                col[lat] = yy * pcos - xx * psin;
            }
        }

        // A world axis associated with a missing grid axis is used to find
        // the position on the supplied grid axes only if the others are
        // inadequate. If one celestial axis is associated with a supplied
        // grid axis, the parallel direction is preferred to the
        // perpendicular one.
        let supplied = |ret: &[Option<Vec<f64>>], i: usize| ret[wperm[i]].is_some();
        let mut weight: Vec<f64> = (0..nout)
            .map(|i| if supplied(&ret, i) { 1.0 } else { LOW_WEIGHT })
            .collect();
        let mut found = vec![false; nout];
        if let Some(SkyAxes { lon, lat }) = sky {
            let (a, b) = (weight[lon], weight[lat]);
            weight[lon] = if a > b { a } else { b };
            weight[lat] = if a < b { a } else { b };
        }

        // Choose a world axis to determine the position on each supplied
        // grid axis, taking the largest remaining weighted element at each
        // step.
        for k in 0..nsup {
            let (mut big, mut jbig, mut ibig) = (0.0, k, 0);
            for j in k..nsup {
                for i in 0..nout {
                    let val = weight[i] * work[j][i].abs();
                    if !found[i] && val > big {
                        (big, jbig, ibig) = (val, j, i);
                    }
                }
            }

            // If all that remain are zero, the supplied columns are not
            // independent.
            if big == 0.0 {
                return None;
            }

            // Put the column with that element next, and use it to remove
            // the dependence of the later columns on the world axis.
            found[ibig] = true;
            work.swap(k, jbig);
            let (done, rest) = work.split_at_mut(k + 1);
            let col = &done[k];
            for later in rest {
                let fac = later[ibig] / col[ibig];
                for i in 0..nout {
                    later[i] -= fac * col[i];
                }
            }
        }

        // Whether longitude is associated with a supplied grid axis, and
        // whether the supplied grid axes give neither direction on the sky.
        let lonsup = sky.is_some_and(|s| supplied(&ret, s.lon));
        let nosky = sky.is_some_and(|s| !found[s.lon] && !found[s.lat]);

        // The new columns change the remaining world axes: first through the
        // missing grid axes associated with them, then through those left.
        for pass in 0..2 {
            for i in 0..nout {
                if found[i] {
                    continue;
                }
                let j = if pass == 0 {
                    wperm[i]
                } else {
                    ret.iter()
                        .position(Option::is_none)
                        .expect("a missing grid axis is left for each world axis left")
                };
                if ret[j].is_some() {
                    continue;
                }
                found[i] = true;

                // The size of the change.
                let is_sky = sky.is_some_and(|s| i == s.lon || i == s.lat);
                let mut val = pixsize[i];
                if val == 0.0 {
                    val = 1.0;
                    if !is_sky && value[i] != 0.0 && value[i].abs() < val {
                        val = value[i].abs();
                    }
                }
                if 100.0 * rnderr[i] > val {
                    val = 100.0 * rnderr[i];
                }

                let mut col = vec![0.0; nout];
                match sky {
                    Some(SkyAxes { lon, lat }) if is_sky => {
                        if nosky {
                            // Change longitude and latitude separately.
                            // Longitude increases to the left if latitude
                            // increases upwards.
                            col[i] = if i == lon { -val } else { val };
                        } else if i == lon {
                            // Move in the parallel direction.
                            col[lon] = val * pcos;
                            col[lat] = val * psin;
                        } else {
                            // Move in the perpendicular direction, in the
                            // sense that changes the celestial axis
                            // associated with the missing grid axis with the
                            // opposite sign to the change in the other along
                            // the supplied grid axis.
                            if !lonsup {
                                val = -val;
                            }
                            col[lon] = val * psin;
                            col[lat] = -val * pcos;
                        }
                    }
                    _ => col[i] = val,
                }
                ret[j] = Some(col);
            }
        }
    }

    Some(
        ret.into_iter()
            .map(|col| col.expect("every grid axis has a column"))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKY: Option<SkyAxes> = Some(SkyAxes { lon: 0, lat: 1 });

    #[test]
    fn a_square_matrix_is_returned_unchanged() {
        let cols = [Some(vec![1.0, 2.0]), Some(vec![3.0, 4.0])];
        let full = add_columns(2, &cols, None, &[0, 1], &[0.0; 2], &[0.0; 2]).unwrap();
        assert_eq!(full, [vec![1.0, 2.0], vec![3.0, 4.0]]);
    }

    /// The spectrum of a long slit aligned with north: the missing axis is
    /// perpendicular to the slit on the sky with the same pixel size, and
    /// moves longitude in the opposite sense to latitude.
    #[test]
    fn a_missing_sky_axis_is_perpendicular_to_the_slit() {
        let cols = [Some(vec![0.0, 0.5, 0.0]), Some(vec![0.0, 0.0, 10.0])];
        let full = add_columns(3, &cols, SKY, &[2, 0, 1], &[0.0; 3], &[0.0; 3]).unwrap();
        assert_eq!(full[2], [-0.5, 0.0, 0.0]);
    }

    /// With only a spectral axis, longitude and latitude are constant, and
    /// each gets a pixel of one degree.
    #[test]
    fn constant_sky_axes_get_pixels_of_a_degree() {
        let cols = [Some(vec![0.0, 0.0, 10.0])];
        let full = add_columns(3, &cols, SKY, &[1, 2, 0], &[0.0; 3], &[0.0; 3]).unwrap();
        assert_eq!(full[1], [-1.0, 0.0, 0.0]);
        assert_eq!(full[2], [0.0, 1.0, 0.0]);
    }

    /// The pixel of a constant axis is no larger than its value, and at least
    /// 100 times the rounding error in the value.
    #[test]
    fn the_pixel_of_a_constant_axis_suits_its_value() {
        let cols = [Some(vec![1.0, 0.0])];
        for (value, rnderr, want) in [
            (0.0, 0.0, 1.0),
            (1.6e-16, 0.0, 1.6e-16),
            (250.0, 0.0, 1.0),
            (1.0e18, 900.0, 9.0e4),
        ] {
            let full = add_columns(2, &cols, None, &[0, 1], &[0.0, value], &[0.0, rnderr]).unwrap();
            assert_eq!(full[1], [0.0, want], "value {value}");
        }
    }

    /// The missing axis is associated with the only world axis that the
    /// supplied one changes, so it changes the other instead.
    #[test]
    fn a_missing_axis_does_not_repeat_the_supplied_one() {
        let cols = [Some(vec![0.0, 2.0])];
        let full = add_columns(2, &cols, None, &[0, 1], &[0.0; 2], &[0.0; 2]).unwrap();
        assert_eq!(full, [vec![0.0, 2.0], vec![1.0, 0.0]]);
    }

    /// A grid axis given as `None` is missing even though it is not the last.
    #[test]
    fn an_axis_in_the_middle_can_be_missing() {
        let cols = [None, Some(vec![0.0, 3.0])];
        let full = add_columns(2, &cols, None, &[0, 1], &[0.0; 2], &[0.0; 2]).unwrap();
        assert_eq!(full, [vec![1.0, 0.0], vec![0.0, 3.0]]);
    }

    #[test]
    fn dependent_columns_give_none() {
        let cols = [Some(vec![1.0, 1.0, 0.0]), Some(vec![2.0, 2.0, 0.0])];
        assert!(add_columns(3, &cols, None, &[0, 1, 2], &[0.0; 3], &[0.0; 3]).is_none());
        let cols = [Some(vec![0.0, 0.0])];
        assert!(add_columns(2, &cols, None, &[0, 1], &[0.0; 2], &[0.0; 2]).is_none());
    }
}

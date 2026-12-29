// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Encoding auto-detection for FITS headers: C's `GetEncoding`
//! (fitschan.c), which looks for keyword signatures among the cards a read
//! has not consumed.

use super::Encoding;
use super::card_list::CardList;
use super::card_value::{Got, Want, cnv_type};

/// The encoding C's `GetEncoding` chooses when none is set, from the
/// keywords present (`astKeyFields`, which skips cards a read consumed).
pub(crate) fn guess_encoding(cards: &CardList) -> Encoding {
    let kf = |template: &str| cards.key_fields(template, 0).0 > 0;
    let haswcs = kf("CTYPE%d%0c") || kf("CRPIX%d%0c") || kf("CRVAL%d%0c");
    let hascd = kf("CD%1d_%1d%0c");
    let haspc = kf("PC%1d_%1d%0c");
    // RADECSYS, PROJPi or CmVALi without their FITS-WCS equivalents.
    let old_style = || {
        (kf("RADECSYS") && !kf("RADESYS")) || (kf("PROJP%d") && !kf("PV%d_%d")) || kf("C%1dVAL%d")
    };
    if kf("BEGAST%2f") {
        Encoding::Native
    } else if haswcs && looks_like_class(cards) {
        Encoding::FitsClass
    } else if haswcs && has_aips_spec_axis(cards) {
        if hascd || kf("PROJP%d") || kf("LONPOLE") || kf("LATPOLE") {
            Encoding::FitsAipsPP
        } else {
            Encoding::FitsAips
        }
    } else if kf("PLTRAH") {
        Encoding::Dss
    } else if haswcs && kf("PC%3d%3d") {
        Encoding::FitsPc
    } else if haswcs && kf("CD%3d%3d") {
        Encoding::FitsIraf
    } else if haswcs && hascd {
        if old_style() {
            Encoding::FitsIraf
        } else {
            Encoding::FitsWcs
        }
    } else if haswcs && !haspc && !hascd && old_style() {
        Encoding::FitsPc
    } else if haswcs && kf("CROTA%d") {
        Encoding::FitsAips
    } else if haswcs && kf("CRVAL%d%0c") {
        Encoding::FitsWcs
    } else {
        Encoding::Native
    }
}

/// C's `LooksLikeClass`: a DELTAV keyword and a velocity keyword.
fn looks_like_class(cards: &CardList) -> bool {
    let kf = |template: &str| cards.key_fields(template, 0).0 > 0;
    kf("DELTAV")
        && (kf("VLSR") || kf("VELO-OBS") || kf("VELO-HEL") || kf("VELO-EAR") || kf("VELO-LSR"))
}

/// C's `HasAIPSSpecAxis`: whether any of the single-digit CTYPE keywords
/// holds an AIPS spectral axis type that includes the standard of rest.
fn has_aips_spec_axis(cards: &CardList) -> bool {
    let (n, lo, hi) = cards.key_fields("CTYPE%1d", 1);
    if n == 0 {
        return false;
    }
    (lo[0]..=hi[0]).any(|j| {
        cards
            .first_visible(&format!("CTYPE{j}"))
            .and_then(|card| {
                cnv_type(Some(&card.value), Want::String, 10, "")
                    .ok()
                    .flatten()
            })
            .is_some_and(|got| {
                matches!(got, Got::Str(ctype)
                    if is_aips_spectral(&ctype, None).is_some_and(|aips| aips.specsys.is_some()))
            })
    })
}

/// What an AIPS spectral CTYPE stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AipsSpectral {
    /// The FITS-WCS CTYPE.
    pub ctype: &'static str,
    /// The FITS-WCS SPECSYS, or `None` if the standard of rest is not known.
    pub specsys: Option<&'static str>,
}

/// The FITS-WCS equivalent of `ctype` if it is one that AIPS uses for a
/// spectral axis: `FREQ`, `VELO` or `FELO`, either alone or followed by a
/// standard of rest such as `-LSR`.
///
/// `velref` is the value of the VELREF keyword, or `None` if there is none or
/// it does not apply to the axis. Its standard of rest takes precedence over
/// that in the CTYPE, and it gives the definition of velocity used by a `VELO`
/// axis. A value that has no meaning is ignored.
///
/// `FREQ` and `VELO` are also FITS-WCS CTYPE values, `VELO` being a
/// relativistic velocity, so they are only taken to be AIPS values if the
/// standard of rest is given in one of the AIPS ways. `FELO` is used only by
/// AIPS. A `VELO` axis is taken to be a radio velocity if there is no VELREF.
// C: IsAIPSSpectral (fitschan.c). WCSLIB takes `VELO` without VELREF to be an
// optical velocity.
pub(crate) fn is_aips_spectral(ctype: &str, velref: Option<i32>) -> Option<AipsSpectral> {
    const FRAMES: [&str; 7] = [
        "LSRK", "BARYCENT", "TOPOCENT", "LSRD", "GEOCENTR", "SOURCE", "GALACTOC",
    ];
    let (name, rest) = match ctype.trim_end_matches(' ').len() {
        4 => (ctype.get(..4)?, None),
        8 => (ctype.get(..4)?, Some(ctype.get(4..8)?)),
        _ => return None,
    };

    // The standard of rest at the end of the string. "HEL" is used for the
    // barycenter.
    let mut specsys = match rest {
        None => None,
        Some("-LSR" | "LSRK") => Some("LSRK"),
        Some("-LSD") => Some("LSRD"),
        Some("-HEL") => Some("BARYCENT"),
        Some("-EAR" | "-GEO") => Some("GEOCENTR"),
        Some("-OBS" | "-TOP") => Some("TOPOCENT"),
        Some(_) => return None,
    };

    // The definition of velocity is only used by a "VELO" axis.
    let velref = velref.filter(|&v| v >= 0).filter(|&v| {
        usize::try_from(v % 256).is_ok_and(|i| i <= FRAMES.len()) && !(name == "VELO" && v >= 512)
    });
    if let Some(i) = velref.and_then(|v| usize::try_from(v % 256).ok())
        && i > 0
    {
        specsys = Some(FRAMES[i - 1]);
    }

    let ctype = match name {
        "FREQ" if specsys.is_some() => "FREQ    ",
        "VELO" if specsys.is_some() => match velref {
            Some(v) if v < 256 => "VOPT    ",
            _ => "VRAD    ",
        },
        "FELO" => "VOPT-F2W",
        _ => return None,
    };
    Some(AipsSpectral { ctype, specsys })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_fitswcs_cdelt() {
        let header = "\
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
CRVAL1  =              180.0   / Reference value
CRVAL2  =              -45.0   / Reference value
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CDELT1  =           -0.00028   / Pixel scale
CDELT2  =            0.00028   / Pixel scale
RADESYS = 'FK5'                / Reference frame";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsWcs);
    }

    #[test]
    fn detect_fitswcs_cd_matrix() {
        let header = "\
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
CRVAL1  =              180.0   / Reference value
CRVAL2  =              -45.0   / Reference value
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CD1_1   =           -0.00028   / CD matrix
CD2_2   =            0.00028   / CD matrix
RADESYS = 'FK5'                / Reference frame";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsWcs);
    }

    #[test]
    fn detect_iraf_radecsys() {
        let header = "\
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
CRVAL1  =              180.0   / Reference value
CRVAL2  =              -45.0   / Reference value
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CD1_1   =           -0.00028   / CD matrix
CD2_2   =            0.00028   / CD matrix
RADECSYS= 'FK5'                / Old-style reference frame";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsIraf);
    }

    #[test]
    fn detect_pc_3digit() {
        let header = "\
CTYPE1  = 'RA---TAN'           / Axis type
CRVAL1  =              180.0   / Reference value
CRPIX1  =              512.0   / Reference pixel
PC001001=                  1.0 / PC matrix element";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsPc);
    }

    #[test]
    fn detect_aips_crota() {
        let header = "\
CTYPE1  = 'RA---TAN'           / Axis type
CTYPE2  = 'DEC--TAN'           / Axis type
CRVAL1  =              180.0   / Reference value
CRVAL2  =              -45.0   / Reference value
CRPIX1  =              512.0   / Reference pixel
CRPIX2  =              512.0   / Reference pixel
CDELT1  =           -0.00028   / Pixel scale
CDELT2  =            0.00028   / Pixel scale
CROTA2  =                0.0   / Rotation
EPOCH   =             2000.0   / Epoch of observation";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsAips);
    }

    #[test]
    fn detect_aips_spectral() {
        let header = "\
CTYPE1  = 'VELO-LSR'           / Axis type
CRVAL1  =            10000.0   / Reference value
CRPIX1  =                1.0   / Reference pixel
CDELT1  =             1000.0   / Channel width";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsAips);
    }

    #[test]
    fn detect_aipspp_spectral_with_cd() {
        let header = "\
CTYPE1  = 'VELO-LSR'           / Axis type
CRVAL1  =            10000.0   / Reference value
CRPIX1  =                1.0   / Reference pixel
CD1_1   =             1000.0   / CD matrix";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsAipsPP);
    }

    #[test]
    fn detect_class() {
        let header = "\
CTYPE1  = 'RA---TAN'           / Axis type
CRVAL1  =              180.0   / Reference value
CRPIX1  =              512.0   / Reference pixel
DELTAV  =             1000.0   / Velocity increment
VELO-LSR=            10000.0   / Source velocity";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::FitsClass);
    }

    #[test]
    fn detect_dss() {
        let header = "\
PLTRAH  =                   12 / Plate center RA hours
PLTRAM  =                   30 / Plate center RA minutes
PLTRAS  =                 0.0  / Plate center RA seconds
PLTDECSN= '+'                  / Plate center Dec sign";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::Dss);
    }

    #[test]
    fn detect_native() {
        let header = "\
COMMENT  AST +++++++++++++++++++++++++++++++++ AST
COMMENT  AST    Begin ZoomMap                   AST
COMMENT  AST --------------------------------- AST";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::Native);
    }

    #[test]
    fn is_aips_spectral_valid() {
        assert!(is_aips_spectral("VELO-LSR", None).is_some());
        assert!(is_aips_spectral("FREQ-OBS", None).is_some());
        assert!(is_aips_spectral("FELO-HEL", None).is_some());
        assert!(is_aips_spectral("VELO-TOP", None).is_some());
        assert!(is_aips_spectral("FREQ-GEO", None).is_some());
        assert!(is_aips_spectral("FELO-EAR", None).is_some());
        assert!(is_aips_spectral("VELO-LSD", None).is_some());

        assert!(is_aips_spectral("VELO-XYZ", None).is_none());
        assert!(is_aips_spectral("RA---TAN", None).is_none());
        assert!(is_aips_spectral("VELO", None).is_none());
        assert!(is_aips_spectral("VELOCITY", None).is_none());
        assert!(is_aips_spectral("FREQ+LSR", None).is_none());
        assert!(is_aips_spectral("FREQ", None).is_none());
        assert!(is_aips_spectral("WAVELENG", None).is_none());
    }

    #[test]
    fn velref_gives_the_standard_of_rest_and_the_definition_of_velocity() {
        let spectral = |ctype: &str, velref: i32| {
            is_aips_spectral(ctype, Some(velref)).map(|a| (a.ctype.trim_end(), a.specsys))
        };
        for (ctype, velref, expected) in [
            ("VELO-LSR", 257, Some(("VRAD", Some("LSRK")))),
            ("VELO-LSR", 1, Some(("VOPT", Some("LSRK")))),
            ("VELO-LSR", 0, Some(("VOPT", Some("LSRK")))),
            ("VELO-LSR", 256, Some(("VRAD", Some("LSRK")))),
            ("VELO-LSR", 258, Some(("VRAD", Some("BARYCENT")))),
            ("VELO", 257, Some(("VRAD", Some("LSRK")))),
            ("VELO", 3, Some(("VOPT", Some("TOPOCENT")))),
            ("VELO", 256, None),
            ("FREQ", 7, Some(("FREQ", Some("GALACTOC")))),
            ("FREQ", 256, None),
            ("FELO", 256, Some(("VOPT-F2W", None))),
            ("FELO", 262, Some(("VOPT-F2W", Some("SOURCE")))),
            // Values that have no meaning.
            ("VELO-HEL", 8, Some(("VRAD", Some("BARYCENT")))),
            ("VELO-HEL", 513, Some(("VRAD", Some("BARYCENT")))),
            ("FREQ-HEL", 513, Some(("FREQ", Some("LSRK")))),
            ("VELO-HEL", -5, Some(("VRAD", Some("BARYCENT")))),
        ] {
            assert_eq!(spectral(ctype, velref), expected, "{ctype} {velref}");
        }
    }

    #[test]
    fn fallback_to_native() {
        let header = "\
SIMPLE  =                    T / Standard FITS
BITPIX  =                  -32 / Bits per pixel";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::Native);
    }

    #[test]
    fn keyword_native_detected_as_native_encoding() {
        let header = "\
BEGAST_A= 'FrameSet'
NFRAME_A=                    2
ENDAST_A= 'FrameSet'
END
";
        let cards = CardList::from_header(header).unwrap();
        assert_eq!(guess_encoding(&cards), Encoding::Native);
    }
}

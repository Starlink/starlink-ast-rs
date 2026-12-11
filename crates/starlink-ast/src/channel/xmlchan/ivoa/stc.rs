// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The readers of the STC-X elements that make an Stc: the
//! `STCResourceProfile`, `SearchLocation`, `CatalogEntryLocation`,
//! `ObservationLocation` and `ObservatoryLocation` elements, each read into
//! the Stc of its class, and the `ObsDataLocation` element, an observation
//! location read with the position of its observatory.
//!
//! Each of the first five holds `AstroCoordSystem`, `AstroCoordArea` and
//! `AstroCoords` elements, matched by their `ID` and `coord_system_id`
//! attributes.
//! The Stc encapsulates the Region of the first `AstroCoordArea` whose
//! coordinate system is there, in that system's Frame, or a NullRegion
//! when there is no such `AstroCoordArea`; the `AstroCoords` elements in
//! the same system give its AstroCoords KeyMaps and the uncertainty of the
//! Region.
//!
//! The observatory position of an `ObsDataLocation` is the value of the
//! first `AstroCoords` element of its `ObservatoryLocation`.
//! A terrestrial position also gives the ObsLon and ObsLat of each
//! spectral and time axis of the observation location.

// C: xmlchan.c. One function here for each C function, of the same name in
// snake case; the ranges are on each function.
//
// A reader's `Report( FAILURE )` is `return Err(chan.fail(..))`: C goes on
// with the status set, and every later call is then a no-op, so the first
// failure is the one reported either way.
//
// C keeps the index of each element it uses in three KeyMaps keyed by the
// element's ID, and takes the elements back in the order `astMapKey` gives
// the keys; the port uses KeyMaps too, so that order is C's.

use super::super::XmlChan;
use super::super::tree::{XmlElement, XmlItem};
use super::coord_area::{astro_coord_area_reader, fmt_g};
use super::coords::{astro_coords_reader, re_centre_anc};
use super::frames::astro_coord_system_reader;
use super::{Severity, c_buffer, quoted_item, scan_ivoa_element};
use crate::attributes::chr_len;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::find_frame::frame_class_name;
use crate::frames::specframe::as_spec_frame;
use crate::frames::{Frame, FrameRef, SkyFrame, SkySystem, TimeFrame};
use crate::keymap::KeyMap;
use crate::regions::data::RegionGeometry;
use crate::regions::{
    DynRegion, FrameSetting, PointList, Region, STC_ERROR, STC_VALUE,
    StcCatalogEntryLocationBuilder, StcObsDataLocation, StcObsDataLocationBuilder,
    StcResourceProfileBuilder, StcSearchLocationBuilder,
};
use crate::serial::AnyObject;

/// Radians to degrees, as C's `AST__DR2D` gives it.
const DR2D: f64 = 57.295_779_513_082_32;

/// The Earth's equatorial radius in metres, C's `A0`.
const A0: f64 = 6_378_140.0;

/// The Stc an STC metadata element describes: an `STCResourceProfile`,
/// `SearchLocation` or `CatalogEntryLocation` element gives the Stc of that
/// class, and an `ObservationLocation` or `ObservatoryLocation` element an
/// StcObsDataLocation.
///
/// The Stc encapsulates the Region of the first `AstroCoordArea` element
/// whose `coord_system_id` names an `AstroCoordSystem` element there, in
/// that system's Frame.
/// Without one, and with no `AstroCoordArea` at all, it encapsulates a
/// NullRegion in the system of the first `AstroCoords` element, or, when
/// there is none, in the first `AstroCoordSystem`.
/// The `AstroCoords` elements in the system used give the Stc's
/// AstroCoords KeyMaps, moved to the centre of the Region, and the first
/// of them that gives uncertainties gives those of the Region.
/// The element's `ID` attribute is the Stc's Ident.
///
/// Two elements of a kind with the same `ID`, more than one
/// `AstroCoordArea` or more than one uncertainty, and content that is not
/// one of the three kinds, are warned of.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when there is no
/// usable `AstroCoordSystem`, or there are `AstroCoordArea` elements but
/// none in a system that is there, and the errors of the readers of the
/// elements and of making the Stc.
// C: xmlchan.c `StcMetadataReader` (:10547-10947). C's `ancs` array is a
// Vec of KeyMaps, its `uncs` the array of four the coordinate readers fill.
pub(super) fn stc_metadata_reader(chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    let stc_class = elem.name.as_str();

    // The index within `elem` of each element used, keyed by its ID.
    let mut map1 = KeyMap::new();
    let mut map2 = KeyMap::new();
    let mut map3 = KeyMap::new();

    for i in 0..elem.nitem() {
        let item = elem.item(i);
        let mut used = true;
        if let XmlItem::Element(child) = item {
            let name = child.name.as_str();
            // 1, 2 and 3 for C's `map1`, `map2` and `map3`.
            let which = match name {
                "AstroCoordSystem" => Some(1),
                "AstroCoordArea" => Some(2),
                "AstroCoords" => Some(3),
                _ => {
                    used = false;
                    None
                }
            };
            if let Some(which) = which {
                let id = match child.attribute("ID") {
                    Some(v) => v.to_string(),
                    None => {
                        if which != 3 {
                            // C joins two literals with no space between
                            // them (see docs/issues/c-library-quirks.md).
                            chan.report(
                                elem,
                                Severity::Warning,
                                "has no ID attribute. Assuminga null ID value",
                            )?;
                        }
                        String::new()
                    }
                };
                let map = match which {
                    1 => &mut map1,
                    2 => &mut map2,
                    _ => &mut map3,
                };
                if map.map_has_key(&id)? {
                    if which != 3 {
                        let buff = c_buffer(
                            format!(
                                "contains two or more {name} elements with the same ID \
                                 (\"{id}\"). Only the first one will be used"
                            ),
                            200,
                        );
                        chan.report(elem, Severity::Warning, &buff)?;
                    } else {
                        chan.report(
                            elem,
                            Severity::Warning,
                            "contains two or more AstroCoords elements. Only the first one \
                             will be used",
                        )?;
                    }
                } else {
                    map.put_0i(&id, item_index(i), Some(""))?;
                }
            }
        } else {
            used = false;
        }
        if !used && !matches!(item, XmlItem::Comment(_)) && !item.is_white() {
            let text = quoted_item(item);
            let buff = c_buffer(
                format!("contains the following which is being ignored: \"{text}\""),
                200,
            );
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }

    let nsys = map1.map_size();
    let narea = map2.map_size();
    let ncoord = map3.map_size();

    // The first AstroCoordArea whose AstroCoordSystem is there.
    let mut acs: Option<&XmlElement> = None;
    let mut aca: Option<&XmlElement> = None;
    // C's `id` is next read once this loop, or the AstroCoords branch
    // below, has set it.
    let mut id = String::new();
    for j in 0..narea {
        let area = child_at(elem, stored_index(&map2, &map2.map_key(j)?)?);
        aca = Some(area);
        id = match area.attribute("coord_system_id") {
            Some(v) => v.to_string(),
            None => {
                chan.report(
                    area,
                    Severity::Warning,
                    "has no coord_system_id attribute. Assuming a null coord_system_id value",
                )?;
                String::new()
            }
        };
        if map1.map_has_key(&id)? {
            acs = Some(child_at(elem, stored_index(&map1, &id)?));
            break;
        } else {
            let buff = c_buffer(
                format!(
                    "refers to an AstroCoordSystem with ID \"{id}\", but no such \
                     AstroCoordSystem is available within the parent {stc_class}"
                ),
                200,
            );
            chan.report(area, Severity::Warning, &buff)?;
        }
    }

    // Without a matching pair, a NullRegion in the system of the first
    // AstroCoords, or of the first AstroCoordSystem.
    if acs.is_none() {
        aca = None;
        if narea > 0 {
            chan.report(
                elem,
                Severity::Warning,
                "does not contain a pair of matching AstroCoordArea and AstroCoordSystem tags",
            )?;
        } else if ncoord > 0 {
            let aco = child_at(elem, stored_index(&map3, &map3.map_key(0)?)?);
            id = match aco.attribute("coord_system_id") {
                Some(v) => v.to_string(),
                None => {
                    chan.report(
                        aco,
                        Severity::Warning,
                        "has no coord_system_id attribute. Assuming a null coord_system_id \
                         value",
                    )?;
                    String::new()
                }
            };
            if map1.map_has_key(&id)? {
                acs = Some(child_at(elem, stored_index(&map1, &id)?));
            } else {
                return Err(chan.fail(aco, "no corresponding AstroCoordSystem found"));
            }
        } else if nsys > 0 {
            acs = Some(child_at(elem, stored_index(&map1, &map1.map_key(0)?)?));
        } else {
            return Err(chan.fail(elem, "no usable content found"));
        }
    }

    let Some(acs) = acs else {
        return Err(chan.fail(elem, "does not contain a usable AstroCoordSystem"));
    };
    if narea > 1 {
        chan.report(
            elem,
            Severity::Warning,
            "contains more than one AstroCoordArea. Only one will be used",
        )?;
    }

    let mut frm = astro_coord_system_reader(chan, acs)?;

    // The uncertainties of the first AstroCoords in the system that gives
    // any, and the ancillary KeyMaps of all of them.
    let mut gotunc = false;
    let mut reported = false;
    let mut uncs: [Option<DynRegion>; 4] = [None, None, None, None];
    let mut ancs: Vec<KeyMap> = Vec::new();
    for j in 0..ncoord {
        let aco = child_at(elem, stored_index(&map3, &map3.map_key(j)?)?);
        if aco.attribute("coord_system_id") == Some(id.as_str()) {
            let coords = astro_coords_reader(chan, aco, frm.as_mut())?;
            if coords.has_uncertainty() {
                if !gotunc {
                    uncs = coords.uncs;
                    gotunc = true;
                } else if !reported {
                    chan.report(
                        elem,
                        Severity::Warning,
                        "contains more than one specification of the coordinate \
                         uncertainties. Only the first will be used",
                    )?;
                    reported = true;
                }
            }
            if let Some(anc) = coords.anc {
                ancs.push(anc);
            }
        }
    }

    let region = astro_coord_area_reader(chan, aca, frm.as_mut(), &mut uncs, &mut ancs)?;
    re_centre_anc(region.as_ref(), &mut ancs)?;

    let mut stc = match stc_class {
        "STCResourceProfile" => AnyObject::StcResourceProfile(
            StcResourceProfileBuilder::from_dyn(region)
                .coords(ancs)
                .build()?,
        ),
        "SearchLocation" => AnyObject::StcSearchLocation(
            StcSearchLocationBuilder::from_dyn(region)
                .coords(ancs)
                .build()?,
        ),
        "CatalogEntryLocation" => AnyObject::StcCatalogEntryLocation(
            StcCatalogEntryLocationBuilder::from_dyn(region)
                .coords(ancs)
                .build()?,
        ),
        "ObservationLocation" | "ObservatoryLocation" => AnyObject::StcObsDataLocation(
            StcObsDataLocationBuilder::from_dyn(region)
                .coords(ancs)
                .build()?,
        ),
        _ => {
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "astRead(XmlChan): StcMetadataReader knows nothing about the {stc_class} \
                     class (internal AST programming error)."
                ),
            ));
        }
    };

    if let Some(id) = elem.attribute("ID") {
        Frame::set_ident(stc.as_region_mut().expect("an Stc is a Region"), id)?;
    }
    Ok(stc)
}

/// The index `i` of an item of an element, as the integer a KeyMap stores.
fn item_index(i: usize) -> i32 {
    i32::try_from(i).expect("an element holds fewer than 2^31 items")
}

/// The index of an item of an element stored in `map` under `key`.
// C: `astMapGet0I( map, key, &i )` of a key the map holds.
fn stored_index(map: &KeyMap, key: &str) -> AstResult<usize> {
    let i = map.get_0i(key)?.expect("the key is in the map");
    Ok(usize::try_from(i).expect("a stored item index"))
}

/// The element that is item `i` of `elem`.
// C: `(AstXmlElement *) astXmlGetItem( elem, i )` of an item it stored
// because it is an element.
fn child_at(elem: &XmlElement, i: usize) -> &XmlElement {
    match elem.item(i) {
        XmlItem::Element(child) => child,
        _ => unreachable!("only elements are stored"),
    }
}

/// The StcObsDataLocation an `ObsDataLocation` element describes: its
/// `ObservationLocation` read as an Stc, holding the position its
/// `ObservatoryLocation` gives.
///
/// A terrestrial observatory position also becomes the ObsLon and ObsLat
/// of the spectral and time axes of the Stc.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element
/// does not hold one of each, and the errors of reading them.
// C: xmlchan.c `ObsDataLocationReader` (:5747-5830).
pub(super) fn obs_data_location_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
) -> AstResult<AnyObject> {
    let names = ["ObservatoryLocation", "ObservationLocation"];
    let scan = scan_ivoa_element(chan, elem, &names, &[1, 1], &[1, 1])?;

    let mut stc = obs_data_location(stc_metadata_reader(chan, scan.el[1][0])?);
    let obs = observatory_location_reader(chan, scan.el[0][0], &mut stc)?;
    // C: `astStcSetObs( stc, obs )`.
    stc.obs = Some(obs);
    Ok(AnyObject::StcObsDataLocation(stc))
}

/// The StcObsDataLocation [`stc_metadata_reader`] makes from an
/// `ObservationLocation` or `ObservatoryLocation` element.
fn obs_data_location(obj: AnyObject) -> StcObsDataLocation {
    match obj {
        AnyObject::StcObsDataLocation(stc) => stc,
        _ => unreachable!("an observation or observatory location is an StcObsDataLocation"),
    }
}

/// The observatory position an `ObservatoryLocation` element gives: the
/// value of its first `AstroCoords` element, a PointList, with the error
/// of that element as its uncertainty.
///
/// When the position is in a Frame of Domain `GEO_D` (geodetic) or
/// `GEO_C` (geocentric, converted to geodetic, at sea level on the equator
/// of a spherical Earth), the geodetic longitude and latitude become the
/// ObsLon and ObsLat of each SpecFrame and TimeFrame axis of `obs`; a
/// `GEO_C` Frame of the position is relabelled as geodetic.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element
/// gives no position, [`ErrorCode::Inter`] when the position is not a
/// PointList, and the errors of reading the element and of setting the
/// attributes.
// C: xmlchan.c `ObservatoryLocationReader` (:5831-6030). C makes the
// ObsLon and ObsLat settings as text, `ObsLon(<axis>)=<degrees>` with
// AST__DBL_DIG digits, which frame.c `SetAttrib` reads back in radians;
// the port reads the text back at the call site. C's `astGetFrame` of the
// position's current Frame is a pointer into it, so the relabelling
// changes the PointList returned.
fn observatory_location_reader(
    chan: &mut XmlChan,
    elem: &XmlElement,
    obs: &mut StcObsDataLocation,
) -> AstResult<PointList> {
    let stc = obs_data_location(stc_metadata_reader(chan, elem)?);

    let new: DynRegion = if stc.get_stc_n_coord() == 0 {
        return Err(chan.fail(elem, "contains no observatory position"));
    } else {
        let km = stc.get_stc_coord(1)?;
        let Some(mut new) = key_map_region(&km, STC_VALUE)? else {
            return Err(chan.fail(elem, "contains no observatory position"));
        };
        if let Some(err) = key_map_region(&km, STC_ERROR)? {
            new.set_uncertainty(err)?;
        }
        new
    };

    let Some(new) = new.as_any().downcast_ref::<PointList>() else {
        return Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "ObservatoryLocationReader(XmlChan): The observatory location is described \
                 by a {} rather than a PointList (internal AST programming error).",
                crate::regions::class_name(new.as_any())
            ),
        ));
    };
    let mut new = new.clone();

    // C: `astRegTransform( new, NULL, 1, NULL, &frm )`.
    let ps = new.region_points()?;
    let frm = new
        .region_data_mut()
        .frameset
        .frame_mut(FrameRef::Current)?;
    let nax = frm.naxes();
    let mut lon = BAD_VALUE;
    let mut lat = BAD_VALUE;
    let mut lambda = BAD_VALUE;
    let mut phi = BAD_VALUE;
    for i in 0..nax {
        let (pfrm, _) = frm.primary_frame_mut(i);
        let dom = pfrm.domain().to_string();
        if dom == "GEO_C" {
            if lon == BAD_VALUE {
                lon = ps.axis(i)[0];
                pfrm.set_label(1, "Geodetic longitude")?;
            } else {
                lat = ps.axis(i)[0];
                pfrm.set_label(2, "Geodetic latitude")?;
                pfrm.set_domain("GEO_D")?;
            }
        } else if dom == "GEO_D" {
            if lambda == BAD_VALUE {
                lambda = ps.axis(i)[0];
            } else {
                phi = ps.axis(i)[0];
            }
        }
    }

    // A geocentric position, converted to geodetic.
    if lon != BAD_VALUE {
        let mut pos = crate::pal::dcs2c(lon, lat);
        pos[0] *= A0;
        pos[1] *= A0;
        pos[2] *= A0;
        // C ignores the status of `eraGc2gd`, which fails only for an
        // unknown ellipsoid, and the WGS84 ellipsoid is known.
        (lambda, phi, _) = crate::pal::gc2gd(pos).expect("the WGS84 ellipsoid is known");
    }

    if lambda != BAD_VALUE {
        let obslon = ObsAngle::read_back(fmt_g(lambda * DR2D));
        let obslat = ObsAngle::read_back(fmt_g(phi * DR2D));
        let nax = Frame::naxes(obs);
        for i in 0..nax {
            let is_spec_or_time = {
                let obs_frm = obs.region_data().frameset.current();
                let (pfrm, _) = obs_frm.primary_frame(i);
                as_spec_frame(pfrm).is_some() || pfrm.as_any().is::<TimeFrame>()
            };
            if is_spec_or_time {
                reg_set_obs(
                    obs,
                    i + 1,
                    &obslon,
                    "ObsLon",
                    "observers longitude",
                    &|f, v| f.set_obs_lon(v),
                )?;
                reg_set_obs(
                    obs,
                    i + 1,
                    &obslat,
                    "ObsLat",
                    "observers latitude",
                    &|f, v| f.set_obs_lat(v),
                )?;
            }
        }
    }

    Ok(new)
}

/// The Region a KeyMap holds under `key`, if it holds one.
// C: `astMapGet0A( km, key, &o )`, the Object a Region.
fn key_map_region(km: &KeyMap, key: &str) -> AstResult<Option<DynRegion>> {
    Ok(km.get_0a(key)?.flatten().and_then(AnyObject::into_region))
}

/// An ObsLon or ObsLat value as frame.c reads it back from its text: the
/// text, and the angle read, `None` when the text is not read to its end.
// C: frame.c `SetAttrib`, its ObsLat and ObsLon branches: a leading sign
// letter (none in a number C formats), then the value unformatted by axis
// 2 of an FK5 SkyFrame, which must read the rest of the text.
struct ObsAngle {
    /// The formatted value.
    text: String,
    /// The angle read back, or the error of reading it.
    value: AstResult<Option<f64>>,
}

impl ObsAngle {
    /// `text`, a value in degrees, read back in radians.
    fn read_back(text: String) -> ObsAngle {
        let mut sky = SkyFrame::new(SkySystem::Fk5);
        let value = sky.set_format_str(2, "dms.2").and_then(|()| {
            sky.unformat(2, &text)
                .map(|(v, nc)| (nc == chr_len(&text)).then_some(v))
        });
        ObsAngle { text, value }
    }
}

/// Give both Frames of `obs`, the encapsulated Region and the AstroCoords
/// Regions, on the primary Frame of axis `axis` (1-based), the ObsLon or
/// ObsLat `angle`, so that the Stc is not remapped.
///
/// # Errors
///
/// [`ErrorCode::Attin`] when the angle's text was not read to its end, and
/// the errors of setting it.
// C: `astRegSetAttrib( obs, "ObsLon(<axis>)=<value>", NULL )`, or ObsLat.
// cmpframe.c and frame.c `SetAttrib` take an axis-qualified Frame
// attribute to the primary Frame of the axis, which a Frame that is not
// compound is itself.
fn reg_set_obs(
    obs: &mut StcObsDataLocation,
    axis: usize,
    angle: &ObsAngle,
    name: &str,
    what: &str,
    set: &dyn Fn(&mut dyn Frame, f64) -> AstResult<()>,
) -> AstResult<()> {
    let apply = |frame: &mut dyn Frame, axis: usize| {
        let (pfrm, _) = frame.primary_frame_mut(axis - 1);
        match &angle.value {
            Ok(Some(v)) => set(pfrm, *v),
            Ok(None) => Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetAttrib({}): Invalid value for {name} ({what}) \"{}\".",
                    frame_class_name(pfrm),
                    angle.text
                ),
            )),
            Err(e) => Err(e.clone()),
        }
    };
    obs.reg_frame_attrib(&FrameSetting::new(Some(axis), &apply))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{element, fixture};
    use super::*;

    /// `teststc-eg1.xml` is an StcResourceProfile of an Interval, which
    /// takes the Ident of the AstroCoordArea's ID, and one AstroCoords
    /// KeyMap.
    #[test]
    fn eg1_is_an_stc_resource_profile() {
        let elem = element(&fixture("teststc-eg1.xml"), "STCResourceProfile");
        let obj = stc_metadata_reader(&mut XmlChan::new(), &elem).expect("read");
        let AnyObject::StcResourceProfile(stc) = obj else {
            panic!("not an StcResourceProfile: {obj:?}");
        };
        assert_eq!(stc.region_class(), "Interval");
        assert_eq!(Frame::ident(&stc), "AllSky-CXO");
        assert_eq!(stc.get_stc_n_coord(), 1);
    }

    /// `teststc-eg5.xml`'s observatory is a PointList in a geodetic Frame,
    /// whose longitude and latitude become the ObsLon and ObsLat of the
    /// observation's time and spectral axes.
    #[test]
    fn eg5_observatory_position_sets_obs_lon_and_lat() {
        let elem = element(&fixture("teststc-eg5.xml"), "ObsDataLocation");
        let obj = obs_data_location_reader(&mut XmlChan::new(), &elem).expect("read");
        let AnyObject::StcObsDataLocation(stc) = obj else {
            panic!("not an StcObsDataLocation: {obj:?}");
        };
        let pos = stc.obs().expect("an observatory position");
        assert_eq!(pos.get_region_frame().domain(), "GEO_D-TIME");
        let frm = stc.get_region_frame();
        let lon = 248.4056_f64.to_radians();
        let lat = 31.9586_f64.to_radians();
        for axis in [2, 3] {
            let (pfrm, _) = frm.primary_frame(axis);
            assert!((pfrm.obs_lon() - lon).abs() < 1e-12, "axis {axis}");
            assert!((pfrm.obs_lat() - lat).abs() < 1e-12, "axis {axis}");
        }
    }

    /// An element of none of the three kinds fails, after the warning of
    /// what it ignores.
    #[test]
    fn no_usable_content_fails() {
        let text = "<STCResourceProfile xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\">\
                    <Foo/></STCResourceProfile>";
        let elem = element(text, "STCResourceProfile");
        let mut chan = XmlChan::new();
        let err = stc_metadata_reader(&mut chan, &elem).expect_err("no content");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <STCResourceProfile \
             xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\"> element: no usable \
             content found"
        );
    }
}

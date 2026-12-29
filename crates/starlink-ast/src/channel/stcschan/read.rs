// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The STC-S reader, in two passes: the words of a description become a
//! KeyMap of properties, and the properties become Regions.
//!
//! [`read_props`] walks the words with a state machine whose state names
//! the item looked for next.
//! A word that does not fit the current state is not consumed: the state
//! moves on and the same word is tried in the next one.
//! The properties of each sub-phrase are kept, as the words that gave them,
//! in a KeyMap of their own, stored in the returned KeyMap under
//! `TIME_PROPS`, `SPACE_PROPS`, `VELOCITY_PROPS`, `SPECTRAL_PROPS` or
//! `REDSHIFT_PROPS`; numeric properties are stored a second time as
//! numbers.
//! [`read_space_args`] reads the arguments of a spatial region, a compound
//! region's argument regions each going in a KeyMap of its own under
//! `REGION1`, `REGION2`, ..., with their number under `NREG`.
//!
//! C stores each new sub-phrase KeyMap, and each argument-region KeyMap, in
//! its parent as soon as it is created and goes on filling it through the
//! shared pointer.
//! A KeyMap here owns its entries by value, so a child KeyMap is filled
//! first and stored in its parent when C would release its pointer to it:
//! a sub-phrase KeyMap when the next sub-phrase starts or the reading ends,
//! an argument-region KeyMap after its arguments are read.
//! No other entry is stored in the parent in between, so the parent ends
//! with the same entries in the same order.
//! A KeyMap is stored only when the reading succeeds, as C deletes the
//! whole result on an error.
//!
//! [`read`] then makes the Frame of each sub-phrase, and from its properties
//! a Region enclosing it and a PointList of its coordinate, and combines
//! those of the sub-phrases into Prisms.
//! A KeyMap C reads through a pointer it shares with the result is used in
//! place here: the space sub-phrase's, whose KeyError [`make_space_region`]
//! sets and clears, is reached with `KeyMap::object_mut`, so the returned
//! properties show the change as C's do; the others are only read, and are
//! copied out.

// C: stcschan.c `ReadProps` (3547-4847), `ReadSpaceArgs` (4848-5352),
// `SpaceId` (5749-5833), `Read` (2559-3546), `MakeSpaceRegion` (1997-2354),
// `BoxCorners` (552-700), `SetUnc` (5450-5560) and `SinglePointList`
// (5561-5637).

use super::super::base::ChannelBase;
use super::StcsChan;
use super::words::WordContext;
use crate::attributes::sscanf;
use crate::constants::{BAD_VALUE, MAX_STCS_NESTING};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::frames::find_frame;
use crate::frames::{
    BasicFrame, BasicFrameBuilder, Frame, SkyFrame, SkySystem, SpecFrame, SpecSystem, StdOfRest,
    TimeFrame, TimeScale, TimeSystem,
};
use crate::keymap::KeyMap;
use crate::mappings::Mapping;
use crate::regions::{
    BoxRegionBuilder, CircleBuilder, CmpOperator, CmpRegionBuilder, DynRegion, EllipseBuilder,
    IntervalBuilder, NullRegionBuilder, PointListBuilder, PolygonBuilder, PrismBuilder, Region,
};
use crate::serial::AnyObject;

/// The most numeric values read for an `Error`, `Resolution`, `Size` or
/// `PixSize` property, or for a space `Position`.
// C: ReadProps `MAXVAL`.
const MAXVAL: usize = 6;

/// The kinds of spatial region a space sub-phrase can describe.
// C: stcschan.c `*_ID` values for spatial regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SpaceId {
    /// The whole sky.
    AllSky,
    /// A box given by its centre and sides.
    Box,
    /// A circle given by its centre and radius.
    Circle,
    /// A convex hull, which AST does not support.
    Convex,
    /// The difference of two regions.
    Difference,
    /// An ellipse given by its centre, radii and position angle.
    Ellipse,
    /// The intersection of two or more regions.
    Intersection,
    /// The negation of a region.
    Not,
    /// A polygon given by its vertices.
    Polygon,
    /// A single position.
    Position,
    /// An interval given by its lower and upper limits.
    PositionInterval,
    /// The union of two or more regions.
    Union,
}

/// The kind of spatial region `word` names, matched without regard to case,
/// or `None` if it names none.
// C: stcschan.c `SpaceId`.
pub(super) fn space_id(word: &str) -> Option<SpaceId> {
    if chr_match(word, "PositionInterval") {
        Some(SpaceId::PositionInterval)
    } else if chr_match(word, "AllSky") {
        Some(SpaceId::AllSky)
    } else if chr_match(word, "Circle") {
        Some(SpaceId::Circle)
    } else if chr_match(word, "Ellipse") {
        Some(SpaceId::Ellipse)
    } else if chr_match(word, "Box") {
        Some(SpaceId::Box)
    } else if chr_match(word, "Polygon") {
        Some(SpaceId::Polygon)
    } else if chr_match(word, "Convex") {
        Some(SpaceId::Convex)
    } else if chr_match(word, "Union") {
        Some(SpaceId::Union)
    } else if chr_match(word, "Intersection") {
        Some(SpaceId::Intersection)
    } else if chr_match(word, "Difference") {
        Some(SpaceId::Difference)
    } else if chr_match(word, "Not") {
        Some(SpaceId::Not)
    } else if chr_match(word, "Position") {
        Some(SpaceId::Position)
    } else {
        None
    }
}

/// The kinds of time sub-phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TimeId {
    TimeInterval,
    StartTime,
    StopTime,
    Time,
}

/// The kinds of velocity sub-phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VelId {
    VelocityInterval,
    Velocity,
}

/// The kinds of spectral sub-phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpecId {
    SpectralInterval,
    Spectral,
}

/// The kinds of redshift sub-phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RedId {
    RedshiftInterval,
    Redshift,
}

/// The item [`read_props`] looks for next.
// C: ReadProps `enum look_for_type`, in C's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LookFor {
    Error,
    FillFactor,
    Flavour,
    Frame,
    Limits,
    PixSize,
    Position,
    // C also declares POSITION_INTERVAL here, after POSITION, but never
    // assigns it to look_for (a PositionInterval is read by
    // `read_space_args`), so its state is not ported.
    RedshiftIdentifier,
    RedSpecLabel,
    RedSpecValue,
    Refpos,
    Resolution,
    Size,
    SpaceIdentifier,
    SpectralIdentifier,
    Start,
    Stop,
    Time,
    TimeIdentifier,
    TimeLabel,
    TimeScale,
    TypeDoppler,
    Unit,
    VelocityIdentifier,
    Velocity,
}

/// C's `astChr2Double`: the value of `word` if, but for leading and
/// trailing white space, it is wholly a number, else [`BAD_VALUE`]; a null
/// word is not a number.
// C: memory.c `astChr2Double_`, which also reads an integer followed by a
// dot, such as "1.", for C libraries whose sscanf does not.
fn chr2double(word: Option<&str>) -> f64 {
    let Some(s) = word else {
        return BAD_VALUE;
    };
    let len = s.len();
    let scan = sscanf(s, " %lg %n");
    let mut result = if scan.ret != 1 || scan.count(1) < len {
        BAD_VALUE
    } else {
        scan.double(0)
    };
    let scan = sscanf(s, " %d. %n");
    if scan.ret == 1 && scan.count(1) >= len {
        result = f64::from(scan.int(0));
    }
    result
}

/// Whether `word` matches `pattern` without regard to case.
///
/// A null word matches nothing.
// C passes a NULL word, which the tokenizer returns once the reader has
// marked its input done, straight to `astChrMatch`, which dereferences it.
fn matches(word: &Option<String>, pattern: &str) -> bool {
    word.as_deref().is_some_and(|w| chr_match(w, pattern))
}

/// `word` as C's `printf("%s")` shows it: `(null)` for a null word.
// C passes a NULL word to `astError`'s "%s"; glibc formats it as "(null)".
fn shown(word: &Option<String>) -> &str {
    word.as_deref().unwrap_or("(null)")
}

/// An `AST__BADIN` error with `message`.
fn badin(message: String) -> AstError {
    AstError::new(ErrorCode::Badin, message)
}

/// Stores the KeyMap of the sub-phrase that has been read, if any, in the
/// result under `key`, leaving `props` empty.
fn store_sub_phrase(result: &mut KeyMap, key: Option<&str>, props: &mut KeyMap) -> AstResult<()> {
    if let Some(key) = key {
        let km = std::mem::take(props);
        result.put_0a(key, AnyObject::KeyMap(Box::new(km)), None)?;
    }
    Ok(())
}

/// Reads the STC-S description from `chan`'s source, returning its
/// properties as a KeyMap.
///
/// The KeyMap holds a KeyMap of properties for each sub-phrase the
/// description has, under `TIME_PROPS`, `SPACE_PROPS`, `VELOCITY_PROPS`,
/// `SPECTRAL_PROPS` and `REDSHIFT_PROPS`.
/// The properties are the words of the description, as written.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for a word that has no place in the description or
/// a value that is not what its property needs, and [`ErrorCode::Bgwrd`]
/// for a word that is too long.
// C: stcschan.c `ReadProps`.
pub(super) fn read_props(chan: &mut StcsChan) -> AstResult<KeyMap> {
    let base = &mut chan.base;

    let mut result = KeyMap::new();
    let mut con = WordContext::new();
    let mut word = con.next_word(base)?;
    let mut look_for = LookFor::TimeIdentifier;

    let mut naxes: usize = 0;
    // The KeyMap of the current sub-phrase, and the key it is stored under
    // once a sub-phrase has been found.
    let mut props = KeyMap::new();
    let mut props_key: Option<&str> = None;
    let mut redid: Option<RedId> = None;
    let mut spaceid: Option<SpaceId> = None;
    let mut specid: Option<SpecId> = None;
    // C starts `subphrase` as NULL, which glibc's "%s" shows as "(null)" in
    // a message about a word met before any sub-phrase.
    let mut subphrase: &str = "(null)";
    let mut timeid: Option<TimeId> = None;
    let mut velid: Option<VelId> = None;
    let mut timefrm: Option<TimeFrame> = None;

    // C 3684: loop until every word is interpreted.
    while word.is_some() {
        // Cleared when the current word is to be tried again in the next
        // state rather than replaced by the next word.
        let mut new_word = true;

        match look_for {
            LookFor::TimeIdentifier => {
                // C 3697.
                look_for = LookFor::FillFactor;
                if matches(&word, "TimeInterval") {
                    timeid = Some(TimeId::TimeInterval);
                } else if matches(&word, "StartTime") {
                    timeid = Some(TimeId::StartTime);
                } else if matches(&word, "StopTime") {
                    timeid = Some(TimeId::StopTime);
                } else if matches(&word, "Time") {
                    look_for = LookFor::TimeScale;
                    timeid = Some(TimeId::Time);
                } else {
                    look_for = LookFor::SpaceIdentifier;
                    new_word = false;
                }

                if timeid.is_some() {
                    subphrase = "time";
                    props_key = Some("TIME_PROPS");
                    props.put_0c("ID", shown(&word), None)?;
                    naxes = 1;
                }
            }

            LookFor::SpaceIdentifier => {
                // C 3742.
                timeid = None;
                spaceid = word.as_deref().and_then(space_id);
                if spaceid == Some(SpaceId::Position) {
                    look_for = LookFor::Frame;
                } else if spaceid.is_some() {
                    look_for = LookFor::FillFactor;
                } else {
                    look_for = LookFor::SpectralIdentifier;
                    new_word = false;
                }

                if spaceid.is_some() {
                    subphrase = "space";
                    store_sub_phrase(&mut result, props_key, &mut props)?;
                    props_key = Some("SPACE_PROPS");
                    props.put_0c("ID", shown(&word), None)?;
                }
            }

            LookFor::VelocityIdentifier => {
                // C 3781.
                spaceid = None;
                if matches(&word, "VelocityInterval") {
                    velid = Some(VelId::VelocityInterval);
                    look_for = LookFor::FillFactor;
                } else if matches(&word, "Velocity") {
                    velid = Some(VelId::Velocity);
                    look_for = LookFor::Velocity;
                } else {
                    look_for = LookFor::SpectralIdentifier;
                    new_word = false;
                }

                if velid.is_some() {
                    subphrase = "velocity";
                    store_sub_phrase(&mut result, props_key, &mut props)?;
                    props_key = Some("VELOCITY_PROPS");
                    props.put_0c("ID", shown(&word), None)?;
                }
            }

            LookFor::SpectralIdentifier => {
                // C 3819.
                velid = None;
                if matches(&word, "SpectralInterval") {
                    look_for = LookFor::FillFactor;
                    specid = Some(SpecId::SpectralInterval);
                } else if matches(&word, "Spectral") {
                    look_for = LookFor::Refpos;
                    specid = Some(SpecId::Spectral);
                } else {
                    look_for = LookFor::RedshiftIdentifier;
                    new_word = false;
                }

                if specid.is_some() {
                    subphrase = "spectral";
                    store_sub_phrase(&mut result, props_key, &mut props)?;
                    props_key = Some("SPECTRAL_PROPS");
                    props.put_0c("ID", shown(&word), None)?;
                    naxes = 1;
                }
            }

            LookFor::RedshiftIdentifier => {
                // C 3858.
                specid = None;
                if matches(&word, "RedshiftInterval") {
                    look_for = LookFor::FillFactor;
                    redid = Some(RedId::RedshiftInterval);
                } else if matches(&word, "Redshift") {
                    look_for = LookFor::Refpos;
                    redid = Some(RedId::Redshift);
                } else if word.as_deref().is_some_and(|w| !w.is_empty()) {
                    // C 3876.
                    return Err(badin(format!(
                        "astRead(StcsChan): Unsupported or irrelevant word '{}' found in \
                         STC-S {} sub-phrase: '{}'.",
                        shown(&word),
                        subphrase,
                        con.fragment()
                    )));
                }

                if redid.is_some() {
                    subphrase = "redshift";
                    store_sub_phrase(&mut result, props_key, &mut props)?;
                    props_key = Some("REDSHIFT_PROPS");
                    props.put_0c("ID", shown(&word), None)?;
                    naxes = 1;
                }

                // C 3896: the reading can now end when the words run out.
                con.set_done();
            }

            LookFor::FillFactor => {
                // C 3901.
                if matches(&word, "fillfactor") {
                    word = con.next_word(base)?;
                    if chr2double(word.as_deref()) == BAD_VALUE {
                        return Err(badin(format!(
                            "astRead(StcsChan): Expected a numerical filling factor, but \
                             found '{}' in the {} sub-phrase of STC-S description: '{}'.",
                            shown(&word),
                            subphrase,
                            con.fragment()
                        )));
                    }
                } else {
                    new_word = false;
                }

                if timeid.is_some() {
                    look_for = LookFor::TimeScale;
                } else if spaceid.is_some() {
                    look_for = LookFor::Frame;
                } else if velid.is_some() {
                    look_for = LookFor::Limits;
                } else {
                    look_for = LookFor::Refpos;
                }

                if new_word {
                    props.put_0c("FILLFACTOR", shown(&word), None)?;
                }
            }

            LookFor::TimeScale => {
                // C 3946.
                if [
                    "TT", "TDT", "ET", "TAI", "IAT", "UTC", "TEB", "TDB", "TCG", "TCB", "LST",
                    "nil",
                ]
                .iter()
                .any(|p| matches(&word, p))
                {
                    props.put_0c("TIMESCALE", shown(&word), None)?;
                } else {
                    new_word = false;
                }
                look_for = LookFor::Refpos;
            }

            LookFor::Frame => {
                // C 3977.
                if [
                    "ICRS",
                    "FK5",
                    "FK4",
                    "J2000",
                    "B1950",
                    "ECLIPTIC",
                    "GALACTIC",
                    "GALACTIC_II",
                    "SUPER_GALACTIC",
                    "GEO_C",
                    "GEO_D",
                    "UNKNOWNFrame",
                ]
                .iter()
                .any(|p| matches(&word, p))
                {
                    props.put_0c("FRAME", shown(&word), None)?;
                } else {
                    new_word = false;
                }
                look_for = LookFor::Refpos;
            }

            LookFor::Refpos => {
                // C 4007.
                if [
                    "GEOCENTER",
                    "BARYCENTER",
                    "HELIOCENTER",
                    "TOPOCENTER",
                    "GALACTIC_CENTER",
                    "EMBARYCENTER",
                    "MOON",
                    "MERCURY",
                    "VENUS",
                    "MARS",
                    "JUPITER",
                    "SATURN",
                    "URANUS",
                    "NEPTUNE",
                    "PLUTO",
                    "UNKNOWNRefPos",
                ]
                .iter()
                .any(|p| matches(&word, p))
                {
                    props.put_0c("REFPOS", shown(&word), None)?;
                } else if ["LSR", "LSRK", "LSRD", "LOCAL_GROUP_CENTER"]
                    .iter()
                    .any(|p| matches(&word, p))
                {
                    // C 4034: these apply only to spectral and redshift
                    // sub-phrases.
                    if specid.is_some() || redid.is_some() {
                        props.put_0c("REFPOS", shown(&word), None)?;
                    } else {
                        return Err(badin(format!(
                            "astRead(StcsChan): Illegal reference position '{}' found in \
                             the {} sub-phrase of STC-S description: '{}'.",
                            shown(&word),
                            subphrase,
                            con.fragment()
                        )));
                    }
                } else {
                    new_word = false;
                }

                // C 4054.
                if timeid == Some(TimeId::TimeInterval) || timeid == Some(TimeId::StartTime) {
                    look_for = LookFor::Start;
                } else if timeid == Some(TimeId::StopTime) {
                    look_for = LookFor::Stop;
                } else if timeid == Some(TimeId::Time) {
                    look_for = LookFor::Time;
                } else if spaceid.is_some() {
                    look_for = LookFor::Flavour;
                } else if specid == Some(SpecId::SpectralInterval) {
                    look_for = LookFor::Limits;
                } else if specid == Some(SpecId::Spectral) {
                    look_for = LookFor::RedSpecValue;
                } else if redid.is_some() {
                    look_for = LookFor::TypeDoppler;
                } else {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        "astRead(StcsChan): Sanity check 1 fails in function ReadProps (AST \
                         internal programming error).",
                    ));
                }
            }

            LookFor::Start => {
                // C 4095.
                read_time_value(
                    base,
                    &mut con,
                    &mut word,
                    &mut timefrm,
                    &mut props,
                    "Start time",
                    "START",
                    "MJDSTART",
                )?;
                if timeid == Some(TimeId::TimeInterval) {
                    look_for = LookFor::Stop;
                } else if timeid == Some(TimeId::StartTime) {
                    look_for = LookFor::TimeLabel;
                }
            }

            LookFor::Stop => {
                // C 4151.
                read_time_value(
                    base,
                    &mut con,
                    &mut word,
                    &mut timefrm,
                    &mut props,
                    "Stop time",
                    "STOP",
                    "MJDSTOP",
                )?;
                look_for = LookFor::TimeLabel;
            }

            LookFor::TimeLabel => {
                // C 4201.
                if matches(&word, "Time") {
                    look_for = LookFor::Time;
                } else {
                    new_word = false;
                    look_for = LookFor::Unit;
                }
            }

            LookFor::Time => {
                // C 4213.
                read_time_value(
                    base,
                    &mut con,
                    &mut word,
                    &mut timefrm,
                    &mut props,
                    "Time value",
                    "TIME",
                    "MJDTIME",
                )?;
                look_for = LookFor::Unit;
            }

            LookFor::Flavour => {
                // C 4263.
                if matches(&word, "SPHER2") || matches(&word, "UNITSPHER") {
                    naxes = 2;
                } else if matches(&word, "CART1") {
                    naxes = 1;
                } else if matches(&word, "CART2") {
                    naxes = 2;
                } else if matches(&word, "CART3") || matches(&word, "SPHER3") {
                    naxes = 3;
                } else {
                    naxes = 2;
                    new_word = false;
                }

                if new_word {
                    props.put_0c("FLAVOR", shown(&word), None)?;
                    props.put_0c("FLAVOUR", shown(&word), None)?;
                }

                // C 4298: the region's argument list, which may nest.
                if new_word {
                    word = con.next_word(base)?;
                }
                // A flavour is looked for only in a space sub-phrase.
                let Some(space) = spaceid else {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        "astRead(StcsChan): A space flavour was looked for outside a space \
                         sub-phrase (internal AST programming error).",
                    ));
                };
                // The context is not yet done, so `word` is not `None`.
                word = Some(read_space_args(
                    base,
                    word.unwrap_or_default(),
                    space,
                    naxes,
                    &mut con,
                    &mut props,
                    0,
                )?);
                new_word = false;

                if spaceid == Some(SpaceId::Position) {
                    look_for = LookFor::Unit;
                } else {
                    look_for = LookFor::Position;
                }
            }

            LookFor::Limits => {
                // C 4319.
                let t;
                if velid.is_some() {
                    t = "velocity";
                    look_for = LookFor::Velocity;
                } else if specid.is_some() {
                    t = "spectral";
                    look_for = LookFor::RedSpecLabel;
                } else {
                    t = "redshift";
                    look_for = LookFor::RedSpecLabel;
                }

                if chr2double(word.as_deref()) == BAD_VALUE {
                    return Err(badin(format!(
                        "astRead(StcsChan): Expected a numerical value for a {t} lolimit, \
                         but found '{}' in an STC-S description: '{}'.",
                        shown(&word),
                        con.fragment()
                    )));
                }
                props.put_0c("LOLIMIT", shown(&word), None)?;

                word = con.next_word(base)?;
                if chr2double(word.as_deref()) == BAD_VALUE {
                    return Err(badin(format!(
                        "astRead(StcsChan): Expected a numerical value for a {t} hilimit, \
                         but found '{}' in an STC-S description: '{}'.",
                        shown(&word),
                        con.fragment()
                    )));
                }
                props.put_0c("HILIMIT", shown(&word), None)?;
            }

            LookFor::RedSpecLabel => {
                // C 4359.
                if (specid.is_some() && matches(&word, "Spectral"))
                    || (redid.is_some() && matches(&word, "Redshift"))
                {
                    look_for = LookFor::RedSpecValue;
                } else {
                    new_word = false;
                    look_for = LookFor::Unit;
                }
            }

            LookFor::RedSpecValue => {
                // C 4375.
                let t = if specid.is_some() {
                    "spectral"
                } else {
                    "redshift"
                };
                if chr2double(word.as_deref()) == BAD_VALUE {
                    return Err(badin(format!(
                        "astRead(StcsChan): Expected a numerical {t} value, but found '{}' \
                         in an STC-S description: '{}'.",
                        shown(&word),
                        con.fragment()
                    )));
                }
                let key = if specid.is_some() {
                    "SPECTRAL"
                } else {
                    "REDSHIFT"
                };
                props.put_0c(key, shown(&word), None)?;
                look_for = LookFor::Unit;
            }

            LookFor::Position => {
                // C 4396.
                if matches(&word, "Position") {
                    word = con.next_word(base)?;
                    let mut val = [0.0; MAXVAL];
                    let mut prop = String::new();
                    for v in val.iter_mut().take(naxes) {
                        *v = chr2double(word.as_deref());
                        if *v == BAD_VALUE {
                            return Err(badin(format!(
                                "astRead(StcsChan): Expected another axis value for a space \
                                 Position, but found '{}' in an STC-S description: '{}'.",
                                shown(&word),
                                con.fragment()
                            )));
                        }
                        prop.push_str(shown(&word));
                        prop.push(' ');
                        word = con.next_word(base)?;
                    }
                    prop.pop();
                    props.put_0c("POSITION", &prop, None)?;
                    props.put_1d("DPOSITION", &val[..naxes], None)?;
                }
                new_word = false;
                look_for = LookFor::Unit;
            }

            LookFor::TypeDoppler => {
                // C 4432.
                if matches(&word, "VELOCITY") || matches(&word, "REDSHIFT") {
                    props.put_0c("TYPE", shown(&word), None)?;
                    word = con.next_word(base)?;
                }

                if matches(&word, "OPTICAL")
                    || matches(&word, "RADIO")
                    || matches(&word, "RELATIVISTIC")
                {
                    props.put_0c("DOPPLERDEF", shown(&word), None)?;
                } else {
                    new_word = false;
                }

                look_for = if redid == Some(RedId::RedshiftInterval) {
                    LookFor::Limits
                } else {
                    LookFor::RedSpecValue
                };
            }

            LookFor::Velocity => {
                // C 4455: the value is checked but not stored.
                if matches(&word, "Velocity") {
                    word = con.next_word(base)?;
                    if chr2double(word.as_deref()) == BAD_VALUE {
                        return Err(badin(format!(
                            "astRead(StcsChan): Expected a numerical Velocity value but found \
                             'Velocity {}' in an STC-S description: '{}'.",
                            shown(&word),
                            con.fragment()
                        )));
                    }
                } else {
                    new_word = false;
                }
                look_for = LookFor::Unit;
            }

            LookFor::Unit => {
                // C 4476.
                if matches(&word, "unit") {
                    word = con.next_word(base)?;
                } else {
                    new_word = false;
                }

                if new_word {
                    // C 4491: a space sub-phrase may give a unit per axis,
                    // so read words for as long as they are units allowed
                    // in the sub-phrase. The units match with case.
                    let is = |w: &Option<String>, list: &[&str]| {
                        w.as_deref().is_some_and(|w| list.contains(&w))
                    };
                    let mut prop = String::new();
                    let mut nunit: usize = 0;
                    while (timeid.is_some() && is(&word, &["s", "d", "a", "yr", "cy"]))
                        || (spaceid.is_some()
                            && is(
                                &word,
                                &[
                                    "deg", "arcmin", "arcsec", "m", "mm", "m", "km", "AU", "pc",
                                    "kpc", "Mpc",
                                ],
                            ))
                        || (velid.is_some()
                            && is(
                                &word,
                                &[
                                    "deg", "arcmin", "arcsec", "m", "mm", "km", "AU", "pc", "kpc",
                                    "Mpc",
                                ],
                            ))
                        || is(
                            &word,
                            &[
                                "Hz", "MHz", "GHz", "m", "mm", "um", "nm", "Angstrom", "eV", "keV",
                                "MeV",
                            ],
                        )
                    {
                        prop.push_str(shown(&word));
                        prop.push(' ');
                        nunit += 1;
                        word = con.next_word(base)?;
                    }

                    if nunit == 0 {
                        // The text can end here in a redshift sub-phrase,
                        // the last of a description.
                        return Err(badin(format!(
                            "astRead(StcsChan): Unsupported units ({}) for the {} sub-phrase \
                             within an STC-S description: '{}'.",
                            word.as_deref().unwrap_or(""),
                            subphrase,
                            con.fragment()
                        )));
                    } else if nunit != 1 && nunit != naxes {
                        return Err(badin(format!(
                            "astRead(StcsChan): Incorrect number of units string ({nunit}) \
                             supplied for the {subphrase} sub-phrase within an STC-S \
                             description: '{}'.",
                            con.fragment()
                        )));
                    }
                    prop.pop();
                    props.put_0c("UNIT", &prop, None)?;

                    new_word = false;
                }

                look_for = LookFor::Error;
            }

            LookFor::Error => {
                // C 4576.
                read_value_list(
                    base,
                    &mut con,
                    &mut word,
                    &mut props,
                    subphrase,
                    "Error",
                    "error value",
                    "ERROR",
                    "DERROR",
                )?;
                new_word = false;
                look_for = LookFor::Resolution;
            }

            LookFor::Resolution => {
                // C 4632.
                read_value_list(
                    base,
                    &mut con,
                    &mut word,
                    &mut props,
                    subphrase,
                    "Resolution",
                    "resolution value",
                    "RESOLUTION",
                    "DRESOLUTION",
                )?;
                new_word = false;
                look_for = LookFor::Size;
            }

            LookFor::Size => {
                // C 4688.
                read_value_list(
                    base,
                    &mut con,
                    &mut word,
                    &mut props,
                    subphrase,
                    "Size",
                    "size value",
                    "SIZE",
                    "DSIZE",
                )?;
                new_word = false;
                look_for = LookFor::PixSize;
            }

            LookFor::PixSize => {
                // C 4744.
                read_value_list(
                    base,
                    &mut con,
                    &mut word,
                    &mut props,
                    subphrase,
                    "PixSize",
                    "pixel size",
                    "PIXSIZE",
                    "DPIXSIZE",
                )?;
                new_word = false;

                // C 4794: on to the next sub-phrase.
                if timeid.is_some() {
                    look_for = LookFor::SpaceIdentifier;
                } else if spaceid.is_some() {
                    look_for = LookFor::VelocityIdentifier;
                } else if velid.is_some() {
                    look_for = LookFor::SpectralIdentifier;
                } else if specid.is_some() {
                    look_for = LookFor::RedshiftIdentifier;
                } else {
                    break;
                }
            } // C 4815: C's report of an unknown look_for value is reached
              // only by POSITION_INTERVAL, which is never assigned, so the
              // match here is exhaustive.
        }

        // C 4823.
        if new_word {
            word = con.next_word(base)?;
        }
    }

    // C 4826: the closing read of the tokenizer, which C uses to free its
    // context, still reads the next word from the source.
    con.set_done();
    con.next_word(base)?;

    store_sub_phrase(&mut result, props_key, &mut props)?;
    Ok(result)
}

/// Reads a time value, `JD` or `MJD` followed by a number or an ISO date,
/// storing the words under `key` and the MJD under `mjd_key`.
// C: the START (4095), STOP (4151) and TIME (4213) states of ReadProps,
// which differ only in `label` and the keys.
#[allow(clippy::too_many_arguments)]
fn read_time_value(
    base: &ChannelBase,
    con: &mut WordContext,
    word: &mut Option<String>,
    timefrm: &mut Option<TimeFrame>,
    props: &mut KeyMap,
    label: &str,
    key: &str,
    mjd_key: &str,
) -> AstResult<()> {
    let mut prop = shown(word).to_string();

    let is_jd = matches(word, "JD");
    let mjd = if is_jd || matches(word, "MJD") {
        *word = con.next_word(base)?;
        let value = chr2double(word.as_deref());
        if value == BAD_VALUE {
            return Err(badin(format!(
                "astRead(StcsChan): Expected numerical value in {label}, but found '{} {}' \
                 in STC-S description: '{}'.",
                prop,
                shown(word),
                con.fragment()
            )));
        }
        prop.push(' ');
        prop.push_str(shown(word));
        if is_jd { value - 2400000.5 } else { value }
    } else {
        // An ISO date, checked by reading it with a TimeFrame.
        let frm = timefrm.get_or_insert_with(|| TimeFrame::new(TimeSystem::Mjd));
        let (value, nc) = frm.unformat(1, shown(word))?;
        if nc == 0 {
            return Err(badin(format!(
                "astRead(StcsChan): Expected ISO date string {label}, but found '{}' in an \
                 STC-S description: '{}'.",
                shown(word),
                con.fragment()
            )));
        }
        value
    };

    props.put_0c(key, &prop, None)?;
    props.put_0d(mjd_key, mjd, None)
}

/// Reads the numbers following `keyword`, when the current word is
/// `keyword`, storing them as written under `key` and as numbers under
/// `dkey`.
///
/// The current word is left as the first word that is not a number.
// C: the ERROR (4576), RESOLUTION (4632), SIZE (4688) and PIX_SIZE (4744)
// states of ReadProps, which differ only in the words of their messages
// and the keys.
#[allow(clippy::too_many_arguments)]
fn read_value_list(
    base: &ChannelBase,
    con: &mut WordContext,
    word: &mut Option<String>,
    props: &mut KeyMap,
    subphrase: &str,
    keyword: &str,
    noun: &str,
    key: &str,
    dkey: &str,
) -> AstResult<()> {
    if !matches(word, keyword) {
        return Ok(());
    }
    *word = con.next_word(base)?;
    let mut value = chr2double(word.as_deref());

    let mut val = [0.0; MAXVAL];
    let mut prop = String::new();
    let mut nval = 0;
    while value != BAD_VALUE {
        if nval < MAXVAL {
            val[nval] = value;
            nval += 1;
            prop.push_str(shown(word));
            prop.push(' ');
            *word = con.next_word(base)?;
            value = chr2double(word.as_deref());
        } else {
            return Err(badin(format!(
                "astRead(StcsChan): Too many (more than {MAXVAL}) numerical values found for \
                 the {keyword} property of the {subphrase} sub-phrase within an STC-S \
                 description: '{}'.",
                con.fragment()
            )));
        }
    }

    if nval == 0 {
        return Err(badin(format!(
            "astRead(StcsChan): Expected a numerical {noun} but found '{keyword} {}' for the \
             {subphrase} sub-phrase within an STC-S description: '{}'.",
            shown(word),
            con.fragment()
        )));
    }
    prop.pop();
    props.put_0c(key, &prop, None)?;
    props.put_1d(dkey, &val[..nval], None)
}

/// Reads the arguments of a spatial region of kind `spaceid` in `naxes`
/// dimensions, starting with `word`, and stores them in `props`.
///
/// A compound region's argument regions each go in a KeyMap of their own,
/// holding their `ID` and arguments, stored under `REGION1`, `REGION2`, ...;
/// their number is stored under `NREG`.
///
/// `depth` is the number of compound regions the region is an argument of.
///
/// Returns the first word after the arguments.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for an argument that is not what the region needs,
/// a Convex region, a compound region with the wrong number of argument
/// regions, or compound regions nested more than [`MAX_STCS_NESTING`] deep.
// C: stcschan.c `ReadSpaceArgs`. C's one function is split in two here, so
// that the frame the recursion through compound regions repeats holds only
// the compound region's state; the order of the reads is C's.
pub(super) fn read_space_args(
    base: &ChannelBase,
    word: String,
    spaceid: SpaceId,
    naxes: usize,
    con: &mut WordContext,
    props: &mut KeyMap,
    depth: usize,
) -> AstResult<String> {
    match spaceid {
        SpaceId::Union | SpaceId::Intersection | SpaceId::Difference | SpaceId::Not => {
            read_compound_args(base, word, spaceid, naxes, con, props, depth)
        }
        _ => read_shape_args(base, word, spaceid, naxes, con, props),
    }
}

/// [`read_space_args`] for a region that is not compound.
#[inline(never)]
fn read_shape_args(
    base: &ChannelBase,
    word: String,
    spaceid: SpaceId,
    naxes: usize,
    con: &mut WordContext,
    props: &mut KeyMap,
) -> AstResult<String> {
    let mut word = word;
    let mut vals = [0.0; 6];

    match spaceid {
        SpaceId::PositionInterval => {
            // C 4930.
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "'lolimit' value for a PositionInterval",
            )?;
            if naxes > 0 {
                props.put_0c("LOLIMIT", &prop, None)?;
                props.put_1d("DLOLIMIT", &vals[..naxes], None)?;
            }
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "'hilimit' value for a PositionInterval",
            )?;
            if naxes > 0 {
                props.put_0c("HILIMIT", &prop, None)?;
                props.put_1d("DHILIMIT", &vals[..naxes], None)?;
            }
        }

        SpaceId::AllSky => {
            // C 4977: no arguments.
        }

        SpaceId::Circle => {
            // C 4983.
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "'centre' value for a Circle",
            )?;
            if naxes > 0 {
                props.put_0c("CENTRE", &prop, None)?;
                props.put_1d("DCENTRE", &vals[..naxes], None)?;
            }
            if chr2double(Some(&word)) == BAD_VALUE {
                return Err(badin(format!(
                    "astRead(StcsChan): Expected a radius value for a Circle, but found \
                     '{word}' in an STC-S description: '{}'.",
                    con.fragment()
                )));
            }
            props.put_0c("RADIUS", &word, None)?;
            word = next_space_word(con, base)?;
        }

        SpaceId::Ellipse => {
            // C 5026.
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "centre value for an Ellipse",
            )?;
            if naxes > 0 {
                props.put_0c("CENTRE", &prop, None)?;
                props.put_1d("DCENTRE", &vals[..naxes], None)?;
            }
            for (what, key) in [
                ("the first radius value", "RADIUS1"),
                ("the second radius value", "RADIUS2"),
                ("the position angle value", "POSANGLE"),
            ] {
                if chr2double(Some(&word)) == BAD_VALUE {
                    return Err(badin(format!(
                        "astRead(StcsChan): Expected {what} for an Ellipse, but found \
                         '{word}' in an STC-S description: '{}'.",
                        con.fragment()
                    )));
                }
                props.put_0c(key, &word, None)?;
                word = next_space_word(con, base)?;
            }
        }

        SpaceId::Box => {
            // C 5095.
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "centre value for a Box",
            )?;
            if naxes > 0 {
                props.put_0c("CENTRE", &prop, None)?;
                props.put_1d("DCENTRE", &vals[..naxes], None)?;
            }
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "'bsize' value for a Box",
            )?;
            if naxes > 0 {
                props.put_0c("BSIZE", &prop, None)?;
                props.put_1d("DBSIZE", &vals[..naxes], None)?;
            }
        }

        SpaceId::Polygon => {
            // C 5144: the first vertex, then as many more as there are
            // numbers.
            let vertex_error = |word: &str, con: &WordContext| {
                badin(format!(
                    "astRead(StcsChan): Expected another vertex value for a Polygon, but \
                     found '{word}' in an STC-S description: '{}'.",
                    con.fragment()
                ))
            };
            let mut temp = vec![0.0; naxes];
            let mut prop = String::new();
            for p in temp.iter_mut() {
                let val = chr2double(Some(&word));
                if val == BAD_VALUE {
                    return Err(vertex_error(&word, con));
                }
                *p = val;
                prop.push_str(&word);
                prop.push(' ');
                word = next_space_word(con, base)?;
            }

            let mut nvert = 1;
            let mut val = chr2double(Some(&word));
            while val != BAD_VALUE {
                temp.resize(naxes * (nvert + 1), 0.0);
                for p in temp[naxes * nvert..].iter_mut() {
                    if val == BAD_VALUE {
                        return Err(vertex_error(&word, con));
                    }
                    *p = val;
                    prop.push_str(&word);
                    prop.push(' ');
                    word = next_space_word(con, base)?;
                    val = chr2double(Some(&word));
                }
                nvert += 1;
            }

            if !prop.is_empty() {
                prop.pop();
                props.put_0c("VERTICES", &prop, None)?;
                props.put_1d("DVERTICES", &temp, None)?;
            }
        }

        SpaceId::Convex => {
            // C 5207.
            return Err(badin(format!(
                "astRead(StcsChan): A Convex was found within an STC-S description \
                 ('Convex' regions are not yet supported by AST): {}",
                con.fragment()
            )));
        }

        SpaceId::Position => {
            // C 5217.
            let prop = read_axes(
                base,
                con,
                &mut word,
                &mut vals,
                naxes,
                "axis value for a space Position",
            )?;
            if naxes > 0 {
                props.put_0c("POSITION", &prop, None)?;
                props.put_1d("DPOSITION", &vals[..naxes], None)?;
            }
        }

        SpaceId::Union | SpaceId::Intersection | SpaceId::Difference | SpaceId::Not => {
            // Dispatched to `read_compound_args` by `read_space_args`.
            return Err(AstError::new(
                ErrorCode::Inter,
                "astRead(StcsChan): A compound region was read as a shape (internal AST \
                 programming error).",
            ));
        }
    }

    Ok(word)
}

/// The errors of [`read_compound_args`], kept out of its frame, which the
/// recursion through nested compound regions repeats.
enum CompoundError {
    /// Compound regions nested too deep.
    TooDeep,
    /// No opening parenthesis.
    NoOpening,
    /// A word that is neither a region nor a closing parenthesis.
    NotARegion,
    /// The wrong number of argument regions.
    Count(i32),
}

/// The error `kind` for compound region `spaceid` at `word`.
#[cold]
#[inline(never)]
fn compound_error(
    kind: CompoundError,
    spaceid: SpaceId,
    word: &str,
    con: &WordContext,
) -> AstError {
    let fragment = con.fragment();
    badin(match kind {
        // A port-only limit: C's ReadSpaceArgs recurses without one.
        CompoundError::TooDeep => format!(
            "astRead(StcsChan): Compound regions nested more than {MAX_STCS_NESTING} deep \
             cannot be read from an STC-S description: '{fragment}'."
        ),
        CompoundError::NoOpening => format!(
            "astRead(StcsChan): Expected an opening parenthesis but found '{word}' in an \
             STC-S description: '{fragment}'."
        ),
        CompoundError::NotARegion => format!(
            "astRead(StcsChan): Expected a CoordinateArea or a closing parenthesis but \
             found '{word}' in an STC-S description: '{fragment}'."
        ),
        CompoundError::Count(nreg) => match spaceid {
            SpaceId::Union => format!(
                "astRead(StcsChan): Less than two CoordinateAreas found within a 'Union' \
                 element in an STC-S description: '{fragment}'."
            ),
            SpaceId::Intersection => format!(
                "astRead(StcsChan): Less than two CoordinateAreas found within an \
                 'Intersection' element in an STC-S description: '{fragment}'."
            ),
            SpaceId::Difference => format!(
                "astRead(StcsChan): {nreg} CoordinateArea(s) found within a 'Difference' \
                 element in an STC-S description: '{fragment}'."
            ),
            _ => format!(
                "astRead(StcsChan): {nreg} CoordinateAreas found within a 'Not' element in \
                 an STC-S description: '{fragment}'."
            ),
        },
    })
}

/// [`read_space_args`] for a compound region, whose argument regions are
/// read by calling it again.
// C: the Union, Intersection, Difference and Not case of ReadSpaceArgs
// (5245-5340).
fn read_compound_args(
    base: &ChannelBase,
    word: String,
    spaceid: SpaceId,
    naxes: usize,
    con: &mut WordContext,
    props: &mut KeyMap,
    depth: usize,
) -> AstResult<String> {
    let mut word = word;
    if depth >= MAX_STCS_NESTING {
        return Err(compound_error(CompoundError::TooDeep, spaceid, &word, con));
    }

    // C 5245: the argument list is enclosed in parentheses.
    if !word.starts_with('(') {
        return Err(compound_error(
            CompoundError::NoOpening,
            spaceid,
            &word,
            con,
        ));
    }
    word.remove(0);
    if word.is_empty() {
        word = next_space_word(con, base)?;
    }

    let mut nreg: i32 = 0;
    loop {
        // C 5261: a closing parenthesis ends the list.
        if word.starts_with(')') {
            word.remove(0);
            if word.is_empty() {
                word = next_space_word(con, base)?;
            }
            break;
        }

        let Some(new_spaceid) = space_id(&word) else {
            return Err(compound_error(
                CompoundError::NotARegion,
                spaceid,
                &word,
                con,
            ));
        };

        let mut new_props = KeyMap::new();
        new_props.put_0c("ID", &word, None)?;
        nreg += 1;

        word = next_space_word(con, base)?;
        word = read_space_args(
            base,
            word,
            new_spaceid,
            naxes,
            con,
            &mut new_props,
            depth + 1,
        )?;
        props.put_0a(
            &format!("REGION{nreg}"),
            AnyObject::KeyMap(Box::new(new_props)),
            None,
        )?;
    }

    props.put_0i("NREG", nreg, None)?;

    // C 5305.
    let bad_count = match spaceid {
        SpaceId::Union | SpaceId::Intersection => nreg < 2,
        SpaceId::Difference => nreg != 2,
        _ => nreg != 1,
    };
    if bad_count {
        return Err(compound_error(
            CompoundError::Count(nreg),
            spaceid,
            &word,
            con,
        ));
    }

    Ok(word)
}

/// The next word of a spatial region's arguments.
// The reader marks its input done only after the space sub-phrase, so while
// space arguments are read the tokenizer gives an empty word at the end of
// the source, never `None`.
fn next_space_word(con: &mut WordContext, base: &ChannelBase) -> AstResult<String> {
    Ok(con.next_word(base)?.unwrap_or_default())
}

/// Reads one value for each of `naxes` axes into `vals`, starting with
/// `word`, returning them as written, separated by spaces.
///
/// `what` names the value in the message for a word that is not a number.
// C: the per-axis loops of ReadSpaceArgs.
fn read_axes(
    base: &ChannelBase,
    con: &mut WordContext,
    word: &mut String,
    vals: &mut [f64; 6],
    naxes: usize,
    what: &str,
) -> AstResult<String> {
    let mut prop = String::new();
    for v in vals.iter_mut().take(naxes) {
        *v = chr2double(Some(word));
        if *v == BAD_VALUE {
            return Err(badin(format!(
                "astRead(StcsChan): Expected another {what}, but found '{word}' in an STC-S \
                 description: '{}'.",
                con.fragment()
            )));
        }
        prop.push_str(word);
        prop.push(' ');
        *word = next_space_word(con, base)?;
    }
    prop.pop();
    Ok(prop)
}

/// One degree in radians, C's `AST__DD2R`.
const DD2R: f64 = std::f64::consts::PI / 180.0;

/// The enclosure and coordinate Regions of one sub-phrase.
#[derive(Default)]
struct SubPhrase {
    /// The Region enclosing the coordinates, if any.
    enc: Option<DynRegion>,
    /// The PointList of the coordinate value, if any.
    co: Option<DynRegion>,
}

/// The space Frame of a space sub-phrase, whose class the flavor decides.
// One is made for each read, so the size of the variants does not matter.
#[allow(clippy::large_enum_variant)]
enum SpaceFrame {
    Sky(SkyFrame),
    Basic(BasicFrame),
}

impl SpaceFrame {
    fn frame(&self) -> &dyn Frame {
        match self {
            SpaceFrame::Sky(f) => f,
            SpaceFrame::Basic(f) => f,
        }
    }

    fn frame_mut(&mut self) -> &mut dyn Frame {
        match self {
            SpaceFrame::Sky(f) => f,
            SpaceFrame::Basic(f) => f,
        }
    }
}

/// The KeyMap of sub-phrase properties stored under `key` in `full`, if
/// any.
fn sub_props(full: &KeyMap, key: &str) -> AstResult<Option<KeyMap>> {
    Ok(match full.get_0a(key)? {
        Some(Some(AnyObject::KeyMap(km))) => Some(*km),
        _ => None,
    })
}

/// The values of the vector `key` in `props`, no more than `mxval` of them,
/// as C's `astMapGet1D` returns them, or `None` if there is no such entry.
fn get_1d(props: &KeyMap, key: &str, mxval: usize) -> AstResult<Option<Vec<f64>>> {
    Ok(props.get_1d(key)?.map(|mut v| {
        v.truncate(mxval);
        v
    }))
}

/// The value of `key` in `props`, which `read_props` always stores with
/// the property it was read with.
// C reads such values with no check (`hilim` is left as it was when the
// entry is missing). `read_props` stores HILIMIT whenever it stores
// LOLIMIT. `make_space_region` also reads RADIUS, RADIUS1, RADIUS2 and
// POSANGLE through it, with KeyError set on `props`, so a missing value
// there is the KeyMap's `AST__MPKER` error before this function sees it.
// So the error below is never reached.
fn stored_d(props: &KeyMap, key: &str) -> AstResult<f64> {
    props.get_0d(key)?.ok_or_else(|| {
        AstError::new(
            ErrorCode::Inter,
            format!(
                "astRead(StcsChan): No {key} value in the STC-S properties \
                 (internal AST programming error)."
            ),
        )
    })
}

/// A Region as an [`AnyObject`].
fn region_object(region: &dyn Mapping) -> AstResult<AnyObject> {
    AnyObject::from_mapping(region).ok_or_else(|| {
        AstError::new(
            ErrorCode::Inter,
            "astRead(StcsChan): The Region read has no Object class \
             (internal AST programming error).",
        )
    })
}

/// Reads the STC-S description from `chan`'s source, returning what the
/// StcsArea, StcsCoords and StcsProps attributes select.
///
/// The AstroCoordsArea is a Region and the AstroCoords a PointList, or,
/// when several sub-phrases have them, the Prism of those of the
/// sub-phrases, simplified; the properties are the KeyMap of [`read_props`].
/// One of the three is returned on its own, and two or three in a KeyMap
/// under the keys `AREA`, `COORDS` and `PROPS`.
/// `None` is returned when the one selected is not in the description, as
/// when the source holds no description; the properties alone are always
/// returned, as an empty KeyMap when the source holds no description.
///
/// # Errors
///
/// - The errors of [`read_props`].
/// - [`ErrorCode::Badin`] for a property AST cannot represent, such as an
///   unknown time scale or unsupported units.
/// - [`ErrorCode::Attin`] when none of the three attributes is set, which
///   is reported after the description is read.
/// - With Strict set, [`ErrorCode::Badin`] in place of the first warning.
// C: stcschan.c `Read` (2559-3546).
pub(super) fn read(chan: &mut StcsChan) -> AstResult<Option<AnyObject>> {
    let mut epoch = BAD_VALUE;
    let mut use_co = true;
    let mut use_enc = false;

    // C 2659: the properties of the description.
    let full_props = read_props(chan);
    chan.base.take_read_error()?;
    let mut full_props = full_props?;

    // C 2664: the time sub-phrase.
    let mut time = SubPhrase::default();
    if let Some(props) = sub_props(&full_props, "TIME_PROPS")? {
        time = time_regions(chan, &props, &mut epoch, &mut use_co, &mut use_enc)?;
    }

    // C 2878: the space sub-phrase. Its KeyMap is used in place, as C's
    // `MakeSpaceRegion` leaves its KeyError set to zero.
    let mut space = SubPhrase::default();
    if let Some(AnyObject::KeyMap(props)) = full_props.object_mut("SPACE_PROPS") {
        space = space_regions(chan, props, epoch, &mut use_co, &mut use_enc)?;
    }

    // C 3093: a velocity sub-phrase is not supported.
    if full_props.get_0a("VELOCITY_PROPS")?.is_some() {
        chan.add_warning(
            1,
            "Ignoring a velocity sub-phrase found in an STC-S description.",
            "astRead",
        )?;
    }

    // C 3104: the spectral sub-phrase.
    let mut spec = SubPhrase::default();
    if let Some(props) = sub_props(&full_props, "SPECTRAL_PROPS")? {
        spec = spectral_regions(chan, &props, epoch, &mut use_co, &mut use_enc)?;
    }

    // C 3243: the redshift sub-phrase.
    let mut red = SubPhrase::default();
    if let Some(props) = sub_props(&full_props, "REDSHIFT_PROPS")? {
        red = redshift_regions(chan, &props, epoch, &mut use_co, &mut use_enc)?;
    }

    // C 3417: the full position, from the positions of the sub-phrases.
    let full_co = if use_co {
        combine([&time.co, &space.co, &spec.co, &red.co])?
    } else {
        None
    };

    // C 3463: the full enclosure, from the enclosures of the sub-phrases.
    let full_enc = if use_enc {
        combine([&time.enc, &space.enc, &spec.enc, &red.enc])?
    } else {
        None
    };

    // C 3501: what is to be returned.
    let want_enc = chan.stcs_area();
    let want_co = chan.stcs_coords();
    let want_props = chan.stcs_props();
    let nwant = usize::from(want_enc) + usize::from(want_co) + usize::from(want_props);

    if nwant == 1 {
        if want_enc && let Some(enc) = full_enc {
            Ok(Some(enc))
        } else if want_co && let Some(co) = full_co {
            Ok(Some(co))
        } else if want_props {
            Ok(Some(AnyObject::KeyMap(Box::new(full_props))))
        } else {
            Ok(None)
        }
    } else if nwant > 1 {
        let mut new = KeyMap::new();
        if want_enc && let Some(enc) = full_enc {
            new.put_0a("AREA", enc, None)?;
        }
        if want_co && let Some(co) = full_co {
            new.put_0a("COORDS", co, None)?;
        }
        if want_props {
            new.put_0a("PROPS", AnyObject::KeyMap(Box::new(full_props)), None)?;
        }
        Ok(Some(AnyObject::KeyMap(Box::new(new))))
    } else {
        Err(AstError::new(
            ErrorCode::Attin,
            "astRead(StcsChan): The StcsArea, StcsCoords and StcsProps attributes \
             indicate that nothing is to be returned (possible programming error).",
        ))
    }
}

/// The Prism of the Regions present in `regions`, in order, simplified, or
/// `None` if none is present.
// C: Read 3418-3456 and 3464-3496, which differ only in the Regions.
fn combine(regions: [&Option<DynRegion>; 4]) -> AstResult<Option<AnyObject>> {
    let mut new: Option<DynRegion> = None;
    for region in regions.into_iter().flatten() {
        new = Some(match new {
            Some(prev) => Box::new(PrismBuilder::from_dyn(prev, region.clone_region())?.build()?),
            None => region.clone_region(),
        });
    }
    match new {
        Some(new) => {
            let simplified = (new.as_ref() as &dyn Mapping).simplify()?;
            Ok(Some(region_object(simplified.as_ref())?))
        }
        None => Ok(None),
    }
}

/// The Regions of the time sub-phrase with properties `props`.
///
/// Sets `epoch` to the earliest time the sub-phrase gives, in TDB.
// C: Read 2664-2876.
fn time_regions(
    chan: &mut StcsChan,
    props: &KeyMap,
    epoch: &mut f64,
    use_co: &mut bool,
    use_enc: &mut bool,
) -> AstResult<SubPhrase> {
    let mut start = BAD_VALUE;
    let mut stop = BAD_VALUE;
    let mut time = BAD_VALUE;

    // C 2670: the default TimeFrame.
    let mut timefrm = TimeFrame::new(TimeSystem::Mjd);
    timefrm.clear_system()?;

    // C 2674: the time scale.
    let mut ts: Option<TimeScale> = None;
    let mut new_ts: Option<&str> = None;
    let mut level = 3;

    let tscale = props.get_0c("TIMESCALE")?;
    if let Some(cval) = tscale.as_deref() {
        if chr_match(cval, "TT") {
            ts = Some(TimeScale::Tt);
        } else if chr_match(cval, "TDT") || chr_match(cval, "ET") {
            ts = Some(TimeScale::Tt);
            new_ts = Some("TT");
        } else if chr_match(cval, "TAI") {
            ts = Some(TimeScale::Tai);
        } else if chr_match(cval, "IAT") {
            ts = Some(TimeScale::Tai);
            new_ts = Some("TAI");
        } else if chr_match(cval, "UTC") {
            ts = Some(TimeScale::Utc);
        } else if chr_match(cval, "TEB") {
            ts = Some(TimeScale::Tdb);
            new_ts = Some("TDB");
            level = 1;
        } else if chr_match(cval, "TDB") {
            ts = Some(TimeScale::Tdb);
        } else if chr_match(cval, "TCG") {
            ts = Some(TimeScale::Tcg);
        } else if chr_match(cval, "TCB") {
            ts = Some(TimeScale::Tcb);
        } else if chr_match(cval, "LST") {
            ts = Some(TimeScale::Lmst);
        } else if chr_match(cval, "nil") {
            chan.add_warning(2, "Time scale defaulting to 'TAI'.", "astRead")?;
        } else {
            return Err(badin(format!(
                "astRead(StcsChan): Unknown time scale '{cval}'."
            )));
        }
    } else {
        chan.add_warning(2, "Time scale defaulting to 'TAI'.", "astRead")?;
    }

    // C 2738: a substituted time scale.
    if let (Some(new_ts), Some(cval)) = (new_ts, tscale.as_deref()) {
        chan.add_warning(
            level,
            &format!(
                "AST does not support the '{cval}' time scale. The '{new_ts}' timescale \
                 is being used instead."
            ),
            "astRead",
        )?;
    }

    // C 2746.
    if let Some(ts) = ts {
        timefrm.set_timescale(ts)?;
    }

    // C 2751: only a topocentric reference position is supported.
    let refpos = props
        .get_0c("REFPOS")?
        .unwrap_or_else(|| "UNKNOWNRefPos".to_string());
    if !chr_match(&refpos, "TOPOCENTER") {
        chan.add_warning(
            1,
            &format!(
                "AST only supports topocentric time frames, so 'TOPOCENTER' will be \
                 used in place of '{refpos}'."
            ),
            "astRead",
        )?;
    }

    // C 2768: the times, as MJDs.
    if let Some(v) = props.get_0d("MJDSTART")? {
        start = v;
    }
    if let Some(v) = props.get_0d("MJDTIME")? {
        time = v;
    }
    if let Some(v) = props.get_0d("MJDSTOP")? {
        stop = v;
    }

    // C 2775: the earliest time is the TimeOrigin and the Epoch.
    let mut time_origin = start;
    if time_origin == BAD_VALUE {
        time_origin = time;
    }
    if time_origin == BAD_VALUE {
        time_origin = stop;
    }
    *epoch = time_origin;

    // C 2783.
    if time_origin != BAD_VALUE {
        timefrm.set_time_origin(time_origin);
        if start != BAD_VALUE {
            start -= time_origin;
        }
        if stop != BAD_VALUE {
            stop -= time_origin;
        }
        if time != BAD_VALUE {
            time -= time_origin;
        }
    }

    // C 2791: the epoch in TDB.
    if *epoch != BAD_VALUE && ts != Some(TimeScale::Tdb) {
        let mut tf1 = timefrm.clone();
        tf1.set_timescale(TimeScale::Tdb)?;
        let fs = find_frame::convert(&timefrm, &tf1, &[])?.ok_or_else(|| {
            AstError::new(
                ErrorCode::Inter,
                "astRead(StcsChan): Cannot convert the time frame to TDB \
                 (internal AST programming error).",
            )
        })?;
        *epoch = fs.tran1(&[*epoch], true)?[0];
    }

    // C 2801.
    if *epoch != BAD_VALUE {
        timefrm.set_epoch_mjd(*epoch);
    }

    // C 2804: the enclosure.
    let mut enc: Option<DynRegion> = None;
    if start != BAD_VALUE || stop != BAD_VALUE {
        enc = Some(Box::new(
            IntervalBuilder::new(timefrm.clone(), vec![start], vec![stop])?.build()?,
        ));
        *use_enc = true;
    }

    // C 2812: the coordinate.
    let mut co: Option<DynRegion> = None;
    if time != BAD_VALUE {
        co = Some(single_point_list(&timefrm, &[time], None)?);
    } else {
        *use_co = false;
    }

    // C 2824: a coordinate stands in for a missing enclosure.
    if enc.is_none()
        && let Some(co) = &co
    {
        enc = Some(co.copy_region());
    }

    // C 2827: the filling factor.
    if let Some(enc) = enc.as_mut()
        && let Some(fill) = props.get_0d("FILLFACTOR")?
    {
        enc.set_fill_factor(fill)?;
    }

    // C 2833: the scale from the units of the errors to days.
    let scale = if let Some(cval) = props.get_0c("UNIT")? {
        match cval.as_str() {
            "s" => 1.0 / 86400.0,
            "d" => 1.0,
            "a" | "yr" => 365.25,
            "cy" => 36525.0,
            _ => {
                return Err(badin(format!(
                    "astRead(StcsChan): Unsupported units ({cval}) for the time axis \
                     within an STC-S description."
                )));
            }
        }
    } else {
        1.0 / 86400.0
    };

    // C 2860: the uncertainty.
    if let Some(mut vals) = get_1d(props, "DERROR", 2)? {
        if vals.len() > 1 {
            add_error_range_warning(chan, "time")?;
            vals[0] = 0.5 * (vals[0] + vals[1]);
        }
        set_unc(
            enc.as_mut(),
            co.as_mut(),
            &timefrm,
            false,
            scale,
            &mut vals,
            1,
        )?;
    }

    Ok(SubPhrase { enc, co })
}

/// Warns that an error range in the `what` sub-phrase is replaced by its
/// mid value.
// C: the four warnings of Read at 2862, 3070, 3223 and 3402.
fn add_error_range_warning(chan: &mut StcsChan, what: &str) -> AstResult<()> {
    chan.add_warning(
        1,
        &format!(
            "An STC-S {what} sub-phrase contains an Error range. AST does not support \
             error ranges so the mid value will be used as the error."
        ),
        "astRead",
    )
}

/// The Regions of the space sub-phrase with properties `props`, in a
/// Frame with Epoch `epoch` if that is not [`BAD_VALUE`].
// C: Read 2878-3089.
fn space_regions(
    chan: &mut StcsChan,
    props: &mut KeyMap,
    epoch: f64,
    use_co: &mut bool,
    use_enc: &mut bool,
) -> AstResult<SubPhrase> {
    // C 2884: the flavor decides the class of Frame.
    let mut is_skyframe = false;
    let mut spacefrm = if let Some(cval) = props.get_0c("FLAVOUR")? {
        if chr_match(&cval, "SPHER2") {
            is_skyframe = true;
            SpaceFrame::Sky(SkyFrame::new(SkySystem::Icrs))
        } else if chr_match(&cval, "CART1") {
            SpaceFrame::Basic(BasicFrameBuilder::new(1).build()?)
        } else if chr_match(&cval, "CART2") {
            SpaceFrame::Basic(BasicFrameBuilder::new(2).build()?)
        } else if chr_match(&cval, "CART3") {
            SpaceFrame::Basic(BasicFrameBuilder::new(3).build()?)
        } else {
            return Err(badin(format!(
                "astRead(StcsChan): Unsupported space 'Flavor' ({cval}) found in STC-S \
                 description."
            )));
        }
    } else {
        is_skyframe = true;
        SpaceFrame::Sky(SkyFrame::new(SkySystem::Icrs))
    };

    // C 2913: the frame.
    let sys;
    let cval = if let Some(cval) = props.get_0c("FRAME")? {
        if chr_match(&cval, "ICRS") {
            sys = SkySystem::Icrs;
        } else if chr_match(&cval, "FK5") {
            sys = SkySystem::Fk5;
        } else if chr_match(&cval, "FK4") {
            sys = SkySystem::Fk4;
        } else if chr_match(&cval, "J2000") {
            sys = SkySystem::Fk5;
        } else if chr_match(&cval, "B1950") {
            sys = SkySystem::Fk4;
        } else if chr_match(&cval, "ECLIPTIC") {
            sys = SkySystem::Ecliptic;
        } else if chr_match(&cval, "GALACTIC") || chr_match(&cval, "GALACTIC_II") {
            sys = SkySystem::Galactic;
        } else if chr_match(&cval, "SUPER_GALACTIC") {
            sys = SkySystem::Supergalactic;
        } else if chr_match(&cval, "UNKNOWNFrame") {
            sys = SkySystem::Unknown;
        } else {
            sys = SkySystem::Unknown;
            chan.add_warning(
                1,
                &format!(
                    "'UNKNOWNFrame' being used in place of unsupported frame '{cval}' in \
                     an STC-S description."
                ),
                "astRead",
            )?;
        }
        cval
    } else {
        sys = SkySystem::Unknown;
        chan.add_warning(
            1,
            "Space frame defaulting to 'UNKNOWNFrame' in an STC-S description.",
            "astRead",
        )?;
        "UNKNOWNFrame".to_string()
    };

    // C 2960: the System of a SkyFrame, the Domain of a basic Frame.
    match &mut spacefrm {
        SpaceFrame::Sky(f) => f.set_system(sys),
        SpaceFrame::Basic(f) => f.set_domain(&cval),
    }

    // C 2969.
    if epoch != BAD_VALUE {
        spacefrm.frame_mut().set_epoch_mjd(epoch)?;
    }

    // C 2974: only a topocentric reference position is supported for a
    // SkyFrame.
    let refpos = props
        .get_0c("REFPOS")?
        .unwrap_or_else(|| "UNKNOWNRefPos".to_string());
    if is_skyframe && !chr_match(&refpos, "TOPOCENTER") {
        chan.add_warning(
            1,
            &format!(
                "AST only supports topocentric sky frames, so 'TOPOCENTER' will be used \
                 in place of '{refpos}'."
            ),
            "astRead",
        )?;
    }

    // C 2981.
    let naxes = spacefrm.frame().naxes();

    // C 2984: the units.
    let cval = match props.get_0c("UNIT")? {
        Some(cval) => cval,
        None if is_skyframe => "deg".to_string(),
        None => "m".to_string(),
    };

    // C 2994: a SkyFrame uses radians.
    let scale;
    if is_skyframe {
        scale = match cval.as_str() {
            "deg" | "deg deg" => DD2R,
            "arcmin" | "arcmin arcmin" => DD2R / 60.0,
            "arcsec" | "arcsec arcsec" => DD2R / 3600.0,
            _ => {
                return Err(badin(format!(
                    "astRead(StcsChan): Unsupported units ({cval}) for a spherical \
                     co-ordinate system within an STC-S description."
                )));
            }
        };

    // C 3015: a basic Frame takes the units as given, one word per axis,
    // the last repeated for any axes left.
    } else {
        scale = 1.0;
        let frm = spacefrm.frame_mut();
        frm.set_active_unit(true);
        let words: Vec<&str> = cval.split_whitespace().collect();
        for iaxis in 0..naxes {
            if let Some(word) = words.get(iaxis).or(words.last()) {
                frm.set_unit(iaxis + 1, word)?;
            }
        }
    }

    // C 3042: the enclosure.
    let mut enc = make_space_region(props, spacefrm.frame(), scale)?;
    if enc.is_some() {
        *use_enc = true;
    }

    // C 3048: the coordinate.
    let mut co: Option<DynRegion> = None;
    if let Some(mut vals) = get_1d(props, "DPOSITION", naxes)? {
        for v in &mut vals {
            *v *= scale;
        }
        co = Some(single_point_list(spacefrm.frame(), &vals, None)?);
    } else {
        *use_co = false;
    }

    // C 3060.
    if enc.is_none()
        && let Some(co) = &co
    {
        enc = Some(co.copy_region());
    }

    // C 3063.
    if let Some(enc) = enc.as_mut()
        && let Some(fill) = props.get_0d("FILLFACTOR")?
    {
        enc.set_fill_factor(fill)?;
    }

    // C 3068: the uncertainty.
    if let Some(mut vals) = get_1d(props, "DERROR", 2 * naxes)? {
        let nval = vals.len();
        if nval > naxes {
            add_error_range_warning(chan, "space")?;
            // With fewer than 2*naxes values C averages with elements of its
            // buffer that were never set (stcschan.c:3075); an axis without
            // an upper value here keeps its lower one.
            for iaxis in 0..naxes {
                if let Some(&hi) = vals.get(iaxis + naxes) {
                    vals[iaxis] = 0.5 * (vals[iaxis] + hi);
                }
            }
        } else {
            // `get_1d` returns at least one value: `read_value_list` refuses
            // an empty list, so `nval - 1` cannot underflow.
            vals.resize(naxes, vals[nval - 1]);
        }
        set_unc(
            enc.as_mut(),
            co.as_mut(),
            spacefrm.frame(),
            is_skyframe,
            scale,
            &mut vals,
            naxes,
        )?;
    }

    Ok(SubPhrase { enc, co })
}

/// The standard of rest a spectral or redshift reference position names, or
/// `None` with a warning for one AST does not support, `what` naming the
/// sub-phrase in the warning.
// C: the REFPOS tests of Read at 3115 and 3253, which differ only in the
// sub-phrase named.
fn std_of_rest(chan: &mut StcsChan, props: &KeyMap, what: &str) -> AstResult<Option<StdOfRest>> {
    let Some(cval) = props.get_0c("REFPOS")? else {
        let label = if what == "spectral" {
            "Spectral"
        } else {
            "Redshift"
        };
        chan.add_warning(
            2,
            &format!(
                "{label} reference position defaulting to 'HELIOCENTER' in an STC-S \
                 description."
            ),
            "astRead",
        )?;
        return Ok(None);
    };
    Ok(if chr_match(&cval, "GEOCENTER") {
        Some(StdOfRest::Geocentric)
    } else if chr_match(&cval, "BARYCENTER") {
        Some(StdOfRest::Barycentric)
    } else if chr_match(&cval, "HELIOCENTER") {
        Some(StdOfRest::Heliocentric)
    } else if chr_match(&cval, "TOPOCENTER") {
        Some(StdOfRest::Topocentric)
    } else if chr_match(&cval, "LSR") || chr_match(&cval, "LSRK") {
        Some(StdOfRest::Lsrk)
    } else if chr_match(&cval, "LSRD") {
        Some(StdOfRest::Lsrd)
    } else if chr_match(&cval, "GALACTIC_CENTER") {
        Some(StdOfRest::Galactic)
    } else {
        chan.add_warning(
            1,
            &format!(
                "Using 'HELIOCENTER' in place of unsupported {what} reference position \
                 '{cval}' found in an STC-S description."
            ),
            "astRead",
        )?;
        None
    })
}

/// The enclosure, coordinate, filling factor and uncertainty of a spectral
/// or redshift sub-phrase in `frm`, whose coordinate value is under
/// `value_key`; `what` names the sub-phrase in the warning for an error
/// range.
// C: Read 3191-3238 (spectral) and 3360-3410 (redshift), which differ only
// in the Frame, the key and the sub-phrase named.
fn spectral_axis_regions(
    chan: &mut StcsChan,
    props: &KeyMap,
    frm: &SpecFrame,
    value_key: &str,
    what: &str,
    use_co: &mut bool,
    use_enc: &mut bool,
) -> AstResult<SubPhrase> {
    // The enclosure.
    let mut enc: Option<DynRegion> = None;
    if let Some(lolim) = props.get_0d("LOLIMIT")? {
        let hilim = stored_d(props, "HILIMIT")?;
        enc = Some(Box::new(
            IntervalBuilder::new(frm.clone(), vec![lolim], vec![hilim])?.build()?,
        ));
        *use_enc = true;
    }

    // The coordinate.
    let mut co: Option<DynRegion> = None;
    if let Some(value) = props.get_0d(value_key)? {
        co = Some(single_point_list(frm, &[value], None)?);
    } else {
        *use_co = false;
    }

    // A coordinate stands in for a missing enclosure.
    if enc.is_none()
        && let Some(co) = &co
    {
        enc = Some(co.copy_region());
    }

    // The filling factor.
    if let Some(enc) = enc.as_mut()
        && let Some(fill) = props.get_0d("FILLFACTOR")?
    {
        enc.set_fill_factor(fill)?;
    }

    // The uncertainty.
    if let Some(mut vals) = get_1d(props, "DERROR", 2)? {
        if vals.len() > 1 {
            add_error_range_warning(chan, what)?;
            vals[0] = 0.5 * (vals[0] + vals[1]);
        }
        set_unc(enc.as_mut(), co.as_mut(), frm, false, 1.0, &mut vals, 1)?;
    }

    Ok(SubPhrase { enc, co })
}

/// The Regions of the spectral sub-phrase with properties `props`, in a
/// Frame with Epoch `epoch` if that is not [`BAD_VALUE`].
// C: Read 3104-3239.
fn spectral_regions(
    chan: &mut StcsChan,
    props: &KeyMap,
    epoch: f64,
    use_co: &mut bool,
    use_enc: &mut bool,
) -> AstResult<SubPhrase> {
    // C 3110: the default SpecFrame.
    let mut specfrm = SpecFrame::new(SpecSystem::Wavelen);
    specfrm.clear_system()?;

    // C 3114: the standard of rest.
    if let Some(sor) = std_of_rest(chan, props, "spectral")? {
        specfrm.set_std_of_rest(sor)?;
    }

    // C 3155: the units, which decide the System.
    let cval = props.get_0c("UNIT")?.unwrap_or_else(|| "Hz".to_string());
    match cval.as_str() {
        "Hz" | "MHz" | "GHz" => specfrm.set_system(SpecSystem::Freq)?,
        "m" | "mm" | "um" | "nm" | "Angstrom" => specfrm.set_system(SpecSystem::Wavelen)?,
        "eV" | "keV" | "MeV" => specfrm.set_system(SpecSystem::Energy)?,
        _ => {
            return Err(badin(format!(
                "astRead(StcsChan): Unsupported spectral units ({cval}) found within an \
                 STC-S description."
            )));
        }
    }

    // C 3181.
    specfrm.set_unit(1, &cval)?;

    // C 3184.
    if epoch != BAD_VALUE {
        specfrm.set_epoch_mjd(epoch);
    }

    spectral_axis_regions(
        chan, props, &specfrm, "SPECTRAL", "spectral", use_co, use_enc,
    )
}

/// The Regions of the redshift sub-phrase with properties `props`, in a
/// Frame with Epoch `epoch` if that is not [`BAD_VALUE`].
// C: Read 3243-3411.
fn redshift_regions(
    chan: &mut StcsChan,
    props: &KeyMap,
    epoch: f64,
    use_co: &mut bool,
    use_enc: &mut bool,
) -> AstResult<SubPhrase> {
    // C 3248: the default SpecFrame, with Domain REDSHIFT.
    let mut redfrm = SpecFrame::new(SpecSystem::Wavelen);
    redfrm.clear_system()?;
    redfrm.set_domain("REDSHIFT");

    // C 3252: the standard of rest.
    if let Some(sor) = std_of_rest(chan, props, "redshift")? {
        redfrm.set_std_of_rest(sor)?;
    }

    // C 3294: the redshift type.
    let rtype = props
        .get_0c("TYPE")?
        .unwrap_or_else(|| "REDSHIFT".to_string());
    let velocity = chr_match(&rtype, "VELOCITY");

    // C 3299: the velocity definition gives the System; AST supports only an
    // optical redshift.
    if let Some(cval) = props.get_0c("DOPPLERDEF")? {
        if chr_match(&cval, "OPTICAL") {
            if velocity {
                redfrm.set_system(SpecSystem::Voptical)?;
            } else {
                redfrm.set_system(SpecSystem::Redshift)?;
            }
        } else if chr_match(&cval, "RADIO") {
            if velocity {
                redfrm.set_system(SpecSystem::Vradio)?;
            } else {
                redfrm.set_system(SpecSystem::Redshift)?;
                chan.add_warning(
                    1,
                    "STC-S RADIO redshift not supported. Assuming OPTICAL redshift instead.",
                    "astRead",
                )?;
            }
        } else if chr_match(&cval, "RELATIVISTIC") {
            if velocity {
                redfrm.set_system(SpecSystem::Vrel)?;
            } else {
                redfrm.set_system(SpecSystem::Redshift)?;
                chan.add_warning(
                    1,
                    "STC-S RELATIVISTIC redshift not supported. Assuming OPTICAL redshift \
                     instead.",
                    "astRead",
                )?;
            }
        } else if velocity {
            redfrm.set_system(SpecSystem::Voptical)?;
            chan.add_warning(
                1,
                "Doppler velocity definition defaulting to 'OPTICAL' in an STC-S \
                 description.",
                "astRead",
            )?;
        } else {
            redfrm.set_system(SpecSystem::Redshift)?;
        }
    }

    // C 3342: the units, used only for a velocity.
    let unit = props.get_0c("UNIT")?;
    if velocity {
        redfrm.set_unit(1, unit.as_deref().unwrap_or("km/s"))?;
    } else if let Some(cval) = unit {
        chan.add_warning(
            1,
            &format!("Ignoring units ({cval}) specified for REDSHIFT in an STC-S description."),
            "astRead",
        )?;
    }

    // C 3357.
    if epoch != BAD_VALUE {
        redfrm.set_epoch_mjd(epoch);
    }

    spectral_axis_regions(
        chan, props, &redfrm, "REDSHIFT", "redshift", use_co, use_enc,
    )
}

/// The Region the properties `props` of a space sub-phrase describe, in
/// `frm`, each axis value scaled by `scale` into the units of the Frame,
/// or `None` if the sub-phrase has no region.
///
/// KeyError is set in `props`, and the KeyMaps of its argument regions,
/// while the Region is made, so that a missing property is an error, and
/// cleared after.
///
/// # Errors
///
/// - [`ErrorCode::Mpker`] for a missing property.
/// - [`ErrorCode::Inter`] for a Convex, which AST does not support.
/// - The errors of making the Regions.
// C: stcschan.c `MakeSpaceRegion` (1997-2354).
pub(super) fn make_space_region(
    props: &mut KeyMap,
    frm: &dyn Frame,
    scale: f64,
) -> AstResult<Option<DynRegion>> {
    // C 2074: an error for a missing entry.
    props.set_key_error(true);
    let result = make_space_region_keyed(props, frm, scale);
    // C 2349: C's `astSetKeyError( props, 0 )` is reached with an error
    // set too, where it does nothing.
    if result.is_ok() {
        props.set_key_error(false);
    }
    result
}

/// [`make_space_region`] with KeyError set in `props`.
// C's one function is split in three here, so that the frame the recursion
// through compound regions repeats holds only the compound region's state.
fn make_space_region_keyed(
    props: &mut KeyMap,
    frm: &dyn Frame,
    scale: f64,
) -> AstResult<Option<DynRegion>> {
    // C 2078.
    let id = props.get_0c("ID")?.unwrap_or_default();
    match space_id(&id) {
        Some(
            spaceid @ (SpaceId::Union | SpaceId::Intersection | SpaceId::Difference | SpaceId::Not),
        ) => make_compound_region(props, frm, scale, spaceid),
        spaceid => make_shape_region(props, frm, scale, spaceid),
    }
}

/// [`make_space_region_keyed`] for a region that is not compound.
#[inline(never)]
fn make_shape_region(
    props: &mut KeyMap,
    frm: &dyn Frame,
    scale: f64,
    spaceid: Option<SpaceId>,
) -> AstResult<Option<DynRegion>> {
    // C 2082.
    let naxes = frm.naxes();
    let scaled = |v: Vec<f64>| -> Vec<f64> { v.into_iter().map(|x| x * scale).collect() };
    let vec_of = |props: &KeyMap, key: &str| -> AstResult<Vec<f64>> {
        Ok(get_1d(props, key, naxes)?.unwrap_or_default())
    };

    let result: Option<DynRegion> = match spaceid {
        // C 2087.
        Some(SpaceId::PositionInterval) => {
            let vec1 = scaled(vec_of(props, "DLOLIMIT")?);
            let vec2 = scaled(vec_of(props, "DHILIMIT")?);
            Some(Box::new(
                BoxRegionBuilder::from_dyn_bounds(frm.snapshot(), &vec1, &vec2)?.build()?,
            ))
        }

        // C 2098.
        Some(SpaceId::AllSky) => {
            let mut reg = NullRegionBuilder::from_dyn(frm.snapshot()).build()?;
            reg.set_negated(true);
            Some(Box::new(reg))
        }

        // C 2101.
        Some(SpaceId::Circle) => {
            let vec1 = scaled(vec_of(props, "DCENTRE")?);
            let val1 = stored_d(props, "RADIUS")? * scale;
            Some(Box::new(
                CircleBuilder::from_dyn(frm.snapshot(), vec1)?
                    .radius(val1)
                    .build()?,
            ))
        }

        // C 2109.
        Some(SpaceId::Ellipse) => {
            let vec1 = scaled(vec_of(props, "DCENTRE")?);
            let val1 = stored_d(props, "RADIUS1")?;
            let val2 = stored_d(props, "RADIUS2")?;
            let mut val3 = stored_d(props, "POSANGLE")?;
            let vec2 = [val1 * scale, val2 * scale];
            if !frm.as_any().is::<SkyFrame>() {
                val3 = 90.0 - val3;
            }
            val3 *= DD2R;
            Some(Box::new(
                EllipseBuilder::from_dyn(frm.snapshot(), vec1, vec2, val3)?.build()?,
            ))
        }

        // C 2123.
        Some(SpaceId::Box) => {
            let vec1 = scaled(vec_of(props, "DCENTRE")?);
            let vec2 = scaled(vec_of(props, "DBSIZE")?);
            // `box_corners` refuses a Frame that is not 2-dimensional before
            // it reads these, as C's does.
            let pair = |v: &[f64]| {
                [
                    v.first().copied().unwrap_or(BAD_VALUE),
                    v.get(1).copied().unwrap_or(BAD_VALUE),
                ]
            };
            let vertices = box_corners(frm, &pair(&vec1), &pair(&vec2))?;
            Some(Box::new(
                PolygonBuilder::from_dyn(
                    frm.snapshot(),
                    vertices.into_iter().map(Vec::from).collect(),
                )?
                .build()?,
            ))
        }

        // C 2137: the STC-S vertices are given point by point.
        Some(SpaceId::Polygon) => {
            let nval = props.map_length("DVERTICES")?;
            let temp = get_1d(props, "DVERTICES", nval)?.unwrap_or_default();
            let nvert = temp.len() / naxes;
            let vertices = (0..nvert)
                .map(|ivert| {
                    (0..naxes)
                        .map(|iaxis| temp[ivert * naxes + iaxis] * scale)
                        .collect()
                })
                .collect();
            Some(Box::new(
                PolygonBuilder::from_dyn(frm.snapshot(), vertices)?.build()?,
            ))
        }

        // C 2161.
        Some(SpaceId::Position) => {
            let vec1 = scaled(vec_of(props, "DPOSITION")?);
            Some(single_point_list(frm, &vec1, None)?)
        }

        // C 2166.
        Some(SpaceId::Convex) => {
            return Err(AstError::new(
                ErrorCode::Inter,
                "astRead(StcsChan): No support for Convex in MakeSpaceRegion (internal AST \
                 programming error).",
            ));
        }

        // Dispatched to `make_compound_region` by `make_space_region_keyed`.
        Some(SpaceId::Union | SpaceId::Intersection | SpaceId::Difference | SpaceId::Not) => {
            return Err(AstError::new(
                ErrorCode::Inter,
                "astRead(StcsChan): A compound region was made as a shape (internal AST \
                 programming error).",
            ));
        }

        None => None,
    };

    Ok(result)
}

/// The error of [`make_compound_region`] for an argument region that is
/// missing, kept out of its frame.
// C passes the NULL pointer to astCmpRegion or astNegate, which report it.
#[cold]
#[inline(never)]
fn no_argument_region(key: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "astRead(StcsChan): The compound region's argument {key} gives no region \
             (internal AST programming error)."
        ),
    )
}

/// [`make_space_region_keyed`] for a compound region, its argument regions
/// in the KeyMaps `REGION1`, `REGION2`, ..., each made by calling
/// [`make_space_region`] again.
// C: the compound case of MakeSpaceRegion (2172-2240).
fn make_compound_region(
    props: &mut KeyMap,
    frm: &dyn Frame,
    scale: f64,
    spaceid: SpaceId,
) -> AstResult<Option<DynRegion>> {
    let nreg = props.get_0i("NREG")?.unwrap_or(0);
    let oper = match spaceid {
        SpaceId::Union => CmpOperator::Or,
        SpaceId::Intersection => CmpOperator::And,
        _ => CmpOperator::Xor,
    };

    let mut result: Option<DynRegion> = None;
    for ireg in 0..nreg {
        let key = format!("REGION{}", ireg + 1);
        // C 2199: the KeyMap is used in place, as C's is shared.
        let reg = match props.object_mut(&key) {
            Some(AnyObject::KeyMap(reg_props)) => make_space_region(reg_props, frm, scale)?,
            _ => {
                // C's astMapGet0A reports a missing entry, as KeyError is
                // set.
                props.get_0a(&key)?;
                None
            }
        };
        // An argument whose ID names no region gives none; the reader
        // stores only IDs it knows, so this is not reached from a document.
        let Some(mut reg) = reg else {
            return Err(no_argument_region(&key));
        };

        // C 2208: a Not negates its argument; the others combine the
        // arguments in turn into CmpRegions.
        if spaceid == SpaceId::Not {
            reg.negate();
            result = Some(reg);
        } else if let Some(prev) = result.take() {
            result = Some(Box::new(
                CmpRegionBuilder::from_dyn(prev, reg, oper)?.build()?,
            ));
        } else {
            result = Some(reg);
        }
    }
    Ok(result)
}

/// The corners of the Box with centre `centre` and sides `bsize` in the
/// 2-dimensional `frm`, anti-clockwise in a SkyFrame or a basic Frame.
///
/// The sides are geodesics: the first pair cross the centre at right
/// angles to the first axis, the second pair parallel to it.
///
/// # Errors
///
/// [`ErrorCode::Badin`] if `frm` is not 2-dimensional.
// C: stcschan.c `BoxCorners` (552-700), whose array of the four first-axis
// values then the four second-axis values is here the four corners.
pub(super) fn box_corners(
    frm: &dyn Frame,
    centre: &[f64; 2],
    bsize: &[f64; 2],
) -> AstResult<[[f64; 2]; 4]> {
    use std::f64::consts::{FRAC_PI_2, PI};

    // C 616: a 2-dimensional Frame.
    if frm.naxes() != 2 {
        return Err(badin(format!(
            "astRead(StcsChan): Supplied space frame has {} axes.",
            frm.naxes()
        ))
        .with_context(
            "astRead(StcsChan): Can only use STC Box regions with 2-dimensional space \
             frames.",
        ));
    }

    // C 632: two points on each edge, offsetting from the centre by half the
    // box width or height, then turning by 90 degrees.
    let (rv1, pa) = frm.offset2(centre, FRAC_PI_2, bsize[0] / 2.0)?;
    let (rv2, _) = frm.offset2(&rv1, pa + FRAC_PI_2, bsize[1] / 2.0)?;

    let (lv1, pa) = frm.offset2(centre, -FRAC_PI_2, bsize[0] / 2.0)?;
    let (lv2, _) = frm.offset2(&lv1, pa + FRAC_PI_2, bsize[1] / 2.0)?;

    let (th1, pa) = frm.offset2(centre, 0.0, bsize[1] / 2.0)?;
    let (th2, _) = frm.offset2(&th1, pa + FRAC_PI_2, bsize[0] / 2.0)?;

    let (bh1, pa) = frm.offset2(centre, PI, bsize[1] / 2.0)?;
    let (bh2, _) = frm.offset2(&bh1, pa + FRAC_PI_2, bsize[0] / 2.0)?;

    // C 660: the corners, where the edges cross.
    let tlc = frm.intersect(&lv1, &lv2, &th1, &th2)?;
    let trc = frm.intersect(&rv1, &rv2, &th1, &th2)?;
    let blc = frm.intersect(&lv1, &lv2, &bh1, &bh2)?;
    let brc = frm.intersect(&rv1, &rv2, &bh1, &bh2)?;

    // C 678: anti-clockwise in either kind of Frame.
    let corner = |c: &[f64]| [c[0], c[1]];
    Ok(if frm.as_any().is::<SkyFrame>() {
        [corner(&tlc), corner(&trc), corner(&brc), corner(&blc)]
    } else {
        [corner(&blc), corner(&brc), corner(&trc), corner(&tlc)]
    })
}

/// Stores a Box uncertainty in `reg1` and `reg2`, those that are given,
/// with half-widths the first `nax` values of `error`, each scaled by
/// `scale`, centred at a representative point of the Region.
///
/// In a SkyFrame (`is_skyframe`) the first error value is an arc-distance,
/// converted to the longitude increment it spans at that point.
/// Nothing is done if the first error value is [`BAD_VALUE`], or no Region
/// is given.
/// `error` is left holding the corner of the Box.
// C: stcschan.c `SetUnc` (5450-5560).
fn set_unc(
    reg1: Option<&mut DynRegion>,
    reg2: Option<&mut DynRegion>,
    frm: &dyn Frame,
    is_skyframe: bool,
    scale: f64,
    error: &mut [f64],
    nax: usize,
) -> AstResult<()> {
    // C 5517.
    if error[0] == BAD_VALUE {
        return Ok(());
    }
    let Some(first) = reg1.as_deref().or(reg2.as_deref()) else {
        return Ok(());
    };

    // C 5522: a representative position, half way along the diagonal of
    // the bounding box.
    let (lbnd, ubnd) = first.region_base_box()?;
    let dist = frm.distance(&lbnd, &ubnd)?;
    let spos1 = frm.offset(&lbnd, &ubnd, dist / 2.0)?;

    // C 5534.
    for e in error.iter_mut().take(nax) {
        *e *= scale;
    }

    // C 5540: the longitude increment of the arc-distance error.
    if is_skyframe {
        let (spos2, _) = frm.offset2(&spos1, std::f64::consts::FRAC_PI_2, error[0])?;
        error[0] = frm.ax_distance(1, spos1[0], spos2[0])?;
        if error[0] != BAD_VALUE {
            error[0] = error[0].abs();
        }
    }

    // C 5555: the corner of the Box.
    for (e, s) in error.iter_mut().zip(&spos1).take(nax) {
        *e += s;
    }

    // C 5561.
    let unc = BoxRegionBuilder::from_dyn(frm.snapshot(), spos1, error[..nax].to_vec())?.build()?;
    if let Some(reg1) = reg1 {
        reg1.set_uncertainty(Box::new(unc.clone()))?;
    }
    if let Some(reg2) = reg2 {
        reg2.set_uncertainty(Box::new(unc))?;
    }
    Ok(())
}

/// A PointList holding the single point `pos` in `frm`, with uncertainty
/// `unc` if given.
// C: stcschan.c `SinglePointList` (5561-5637).
fn single_point_list(frm: &dyn Frame, pos: &[f64], unc: Option<DynRegion>) -> AstResult<DynRegion> {
    let nax = frm.naxes();
    // Every caller passes one value per axis of `frm` (the spatial ones the
    // `naxes` DPOSITION values `read_props` always stores), so the slice
    // cannot panic.
    let mut builder = PointListBuilder::from_dyn(frm.snapshot(), vec![pos[..nax].to_vec()])?;
    if let Some(unc) = unc {
        builder = builder.uncertainty(unc);
    }
    Ok(Box::new(builder.build()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props_of(text: &str) -> AstResult<KeyMap> {
        let mut chan = StcsChan::from_string(text);
        read_props(&mut chan)
    }

    fn sub(props: &KeyMap, key: &str) -> KeyMap {
        match props.get_0a(key).unwrap() {
            Some(Some(AnyObject::KeyMap(km))) => *km,
            other => panic!("{key} is not a KeyMap: {other:?}"),
        }
    }

    fn c(km: &KeyMap, key: &str) -> String {
        km.get_0c(key)
            .unwrap()
            .unwrap_or_else(|| panic!("no {key}"))
    }

    #[test]
    fn space_ids_are_case_insensitive() {
        assert_eq!(space_id("circle"), Some(SpaceId::Circle));
        assert_eq!(
            space_id("POSITIONINTERVAL"),
            Some(SpaceId::PositionInterval)
        );
        assert_eq!(space_id("Convex"), Some(SpaceId::Convex));
        assert_eq!(space_id("fred"), None);
    }

    #[test]
    fn position_interval_stores_both_limit_vectors() {
        let props = props_of("PositionInterval ICRS 10 20 30 40").unwrap();
        let sp = sub(&props, "SPACE_PROPS");
        assert_eq!(sp.get_0c("LOLIMIT").unwrap().unwrap(), "10 20");
        assert_eq!(sp.get_0c("HILIMIT").unwrap().unwrap(), "30 40");
        assert_eq!(sp.get_1d("DLOLIMIT").unwrap().unwrap(), [10.0, 20.0]);
        assert_eq!(sp.get_1d("DHILIMIT").unwrap().unwrap(), [30.0, 40.0]);
    }

    #[test]
    fn fillfactor_and_unit_are_kept() {
        let props = props_of("Circle fillfactor 0.5 ICRS 10 20 1 unit arcsec").unwrap();
        let sp = sub(&props, "SPACE_PROPS");
        assert_eq!(c(&sp, "FILLFACTOR"), "0.5");
        assert_eq!(c(&sp, "UNIT"), "arcsec");
        assert_eq!(c(&sp, "CENTRE"), "10 20");
        assert_eq!(c(&sp, "RADIUS"), "1");
        assert_eq!(sp.get_1d("DCENTRE").unwrap().unwrap(), [10.0, 20.0]);
    }

    #[test]
    fn keywords_match_case_insensitively() {
        let props =
            props_of("tIMEiNTERVAL TT GEOCENTER 1996-01-01T00:00:00 1996-01-01T00:30:00").unwrap();
        let tp = sub(&props, "TIME_PROPS");
        // The identifier is stored as written.
        assert_eq!(c(&tp, "ID"), "tIMEiNTERVAL");
        assert_eq!(c(&tp, "TIMESCALE"), "TT");
        assert_eq!(c(&tp, "REFPOS"), "GEOCENTER");
        assert_eq!(c(&tp, "START"), "1996-01-01T00:00:00");
        assert_eq!(c(&tp, "STOP"), "1996-01-01T00:30:00");
        // 1996-01-01 is MJD 50083.
        assert_eq!(tp.get_0d("MJDSTART").unwrap(), Some(50083.0));
        let stop = tp.get_0d("MJDSTOP").unwrap().unwrap();
        assert!((stop - (50083.0 + 0.5 / 24.0)).abs() < 1e-9);
        assert!(!props.map_has_key("SPACE_PROPS").unwrap());
    }

    #[test]
    fn unit_words_keep_their_case() {
        let err = props_of("Circle ICRS 10 20 1 unit ARCSEC").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Unsupported units (ARCSEC) for the space sub-phrase \
             within an STC-S description: 'Circle ICRS 10 20 1 unit ARCSEC'."
        );
    }

    #[test]
    fn unknown_word_is_ast_badin_quoting_the_context() {
        let err = props_of("Circle ICRS 10 20 1 fred").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert!(err.message().starts_with("astRead(StcsChan): "));
        assert!(err.message().contains("fred"));
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Unsupported or irrelevant word 'fred' found in STC-S \
             space sub-phrase: 'Circle ICRS 10 20 1 fred'."
        );
    }

    #[test]
    fn unknown_first_word_names_a_null_sub_phrase() {
        let err = props_of("fred").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Unsupported or irrelevant word 'fred' found in STC-S \
             (null) sub-phrase: 'fred'."
        );
    }

    #[test]
    fn non_numeric_value_is_ast_badin() {
        let err = props_of("Circle ICRS 10 twenty 1").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Expected another 'centre' value for a Circle, but \
             found 'twenty' in an STC-S description: 'Circle ICRS 10 twenty'."
        );
    }

    #[test]
    fn non_numeric_fill_factor_is_ast_badin() {
        let err = props_of("Circle fillfactor half ICRS 10 20 1").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Expected a numerical filling factor, but found 'half' \
             in the space sub-phrase of STC-S description: 'Circle fillfactor half'."
        );
    }

    #[test]
    fn spectral_reference_position_in_space_is_ast_badin() {
        let err = props_of("Circle ICRS LSRK 10 20 1").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Illegal reference position 'LSRK' found in the space \
             sub-phrase of STC-S description: 'Circle ICRS LSRK'."
        );
        // The same position is legal in a spectral sub-phrase.
        let props = props_of("Spectral LSRK 1420.4 unit MHz").unwrap();
        let sp = sub(&props, "SPECTRAL_PROPS");
        assert_eq!(c(&sp, "REFPOS"), "LSRK");
        assert_eq!(c(&sp, "SPECTRAL"), "1420.4");
        assert_eq!(c(&sp, "UNIT"), "MHz");
    }

    #[test]
    fn over_long_word_passes_through_as_ast_bgwrd() {
        let long = "a".repeat(51);
        let err = props_of(&format!("Circle ICRS 10 20 {long}")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Bgwrd);
        assert_eq!(
            err.message(),
            format!(
                "astRead(StcsChan): Word is too long (51 characters): {}...",
                &long[..50]
            )
        );
    }

    #[test]
    fn convex_is_ast_badin() {
        let err = props_of("Convex ICRS 1 2 3 4").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): A Convex was found within an STC-S description \
             ('Convex' regions are not yet supported by AST): Convex ICRS 1"
        );
    }

    #[test]
    fn compound_regions_nest_as_numbered_keymaps() {
        let props = props_of("Union ICRS (Circle 180 10 20 Not (Polygon 1 2 3 4 5 6) Box 1 2 3 4)")
            .unwrap();
        let sp = sub(&props, "SPACE_PROPS");
        assert_eq!(c(&sp, "ID"), "Union");
        assert_eq!(sp.get_0i("NREG").unwrap(), Some(3));
        let r1 = sub(&sp, "REGION1");
        assert_eq!(c(&r1, "ID"), "Circle");
        assert_eq!(c(&r1, "CENTRE"), "180 10");
        assert_eq!(c(&r1, "RADIUS"), "20");
        let r2 = sub(&sp, "REGION2");
        assert_eq!(c(&r2, "ID"), "Not");
        assert_eq!(r2.get_0i("NREG").unwrap(), Some(1));
        let poly = sub(&r2, "REGION1");
        assert_eq!(c(&poly, "VERTICES"), "1 2 3 4 5 6");
        assert_eq!(
            poly.get_1d("DVERTICES").unwrap().unwrap(),
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        );
        let r3 = sub(&sp, "REGION3");
        assert_eq!(c(&r3, "CENTRE"), "1 2");
        assert_eq!(c(&r3, "BSIZE"), "3 4");
        assert_eq!(r3.get_1d("DBSIZE").unwrap().unwrap(), [3.0, 4.0]);
    }

    #[test]
    fn union_of_one_region_is_ast_badin() {
        let err = props_of("Union ICRS (Circle 1 2 3)").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Less than two CoordinateAreas found within a \
             'Union' element in an STC-S description: 'Union ICRS (Circle 1 2 3)'."
        );
    }

    #[test]
    fn more_than_six_error_values_is_ast_badin() {
        let err = props_of("Circle ICRS 1 2 3 Error 1 2 3 4 5 6 7").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Too many (more than 6) numerical values found for the \
             Error property of the space sub-phrase within an STC-S description: \
             '2 3 Error 1 2 3 4 5 6 7'."
        );
    }

    #[test]
    fn a_unit_per_axis_or_one_for_all() {
        let props = props_of("Box ICRS CART3 1 2 3 4 5 6 unit deg deg m").unwrap();
        let sp = sub(&props, "SPACE_PROPS");
        assert_eq!(c(&sp, "FLAVOR"), "CART3");
        assert_eq!(c(&sp, "FLAVOUR"), "CART3");
        assert_eq!(c(&sp, "UNIT"), "deg deg m");
        assert_eq!(sp.get_1d("DCENTRE").unwrap().unwrap(), [1.0, 2.0, 3.0]);

        let err = props_of("Box ICRS CART3 1 2 3 4 5 6 unit deg deg").unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(StcsChan): Incorrect number of units string (2) supplied for the \
             space sub-phrase within an STC-S description: \
             'CART3 1 2 3 4 5 6 unit deg deg'."
        );
    }

    // The document C's teststcschan test1 reads as its third document.
    #[test]
    fn full_description_gives_every_sub_phrase() {
        let text = "TimeInterVal TT GEoCENTER\n\
                    1996-01-01T00:00:00 1996-01-01T00:30:00\n\
                    Time MJD 50814.0 Error 1.2\n\
                    Resolution 0.8 PixSize 1024.0\n\
                    Circle ICRS GEOCENTER 179.0 -11.5 0.5\n\
                    Position 179.0 -11.5 Error 0.000889\n\
                    Resolution 0.001778 Size 0.000333 0.000278\n\
                    PixSIZE 0.000083 0.000083\n\
                    Spectral BARYCENTER 1420.4 unit MHz\n\
                    Resolution 10.0\n\
                    RedshiftInterval BARYCENTER VELOCITY OPTICAL\n\
                    200.0 2300.0 Redshift 300.0\n\
                    Resolution 0.7 PixSize 0.3";
        let props = props_of(text).unwrap();
        assert!(!props.map_has_key("VELOCITY_PROPS").unwrap());

        let tp = sub(&props, "TIME_PROPS");
        assert_eq!(c(&tp, "ID"), "TimeInterVal");
        assert_eq!(c(&tp, "TIMESCALE"), "TT");
        assert_eq!(c(&tp, "REFPOS"), "GEoCENTER");
        assert_eq!(c(&tp, "START"), "1996-01-01T00:00:00");
        assert_eq!(c(&tp, "STOP"), "1996-01-01T00:30:00");
        assert_eq!(c(&tp, "TIME"), "MJD 50814.0");
        assert_eq!(tp.get_0d("MJDTIME").unwrap(), Some(50814.0));
        assert_eq!(c(&tp, "ERROR"), "1.2");
        assert_eq!(tp.get_1d("DERROR").unwrap().unwrap(), [1.2]);
        assert_eq!(c(&tp, "RESOLUTION"), "0.8");
        assert_eq!(c(&tp, "PIXSIZE"), "1024.0");

        let sp = sub(&props, "SPACE_PROPS");
        assert_eq!(c(&sp, "ID"), "Circle");
        assert_eq!(c(&sp, "FRAME"), "ICRS");
        assert_eq!(c(&sp, "REFPOS"), "GEOCENTER");
        // "179.0" is not a flavor, so none is stored.
        assert!(!sp.map_has_key("FLAVOR").unwrap());
        assert_eq!(c(&sp, "CENTRE"), "179.0 -11.5");
        assert_eq!(c(&sp, "RADIUS"), "0.5");
        assert_eq!(c(&sp, "POSITION"), "179.0 -11.5");
        assert_eq!(sp.get_1d("DPOSITION").unwrap().unwrap(), [179.0, -11.5]);
        assert_eq!(c(&sp, "ERROR"), "0.000889");
        assert_eq!(c(&sp, "RESOLUTION"), "0.001778");
        assert_eq!(c(&sp, "SIZE"), "0.000333 0.000278");
        assert_eq!(sp.get_1d("DSIZE").unwrap().unwrap(), [0.000333, 0.000278]);
        assert_eq!(c(&sp, "PIXSIZE"), "0.000083 0.000083");
        assert_eq!(
            sp.get_1d("DPIXSIZE").unwrap().unwrap(),
            [0.000083, 0.000083]
        );

        let spec = sub(&props, "SPECTRAL_PROPS");
        assert_eq!(c(&spec, "ID"), "Spectral");
        assert_eq!(c(&spec, "REFPOS"), "BARYCENTER");
        assert_eq!(c(&spec, "SPECTRAL"), "1420.4");
        assert_eq!(c(&spec, "UNIT"), "MHz");
        assert_eq!(c(&spec, "RESOLUTION"), "10.0");

        let red = sub(&props, "REDSHIFT_PROPS");
        assert_eq!(c(&red, "ID"), "RedshiftInterval");
        assert_eq!(c(&red, "REFPOS"), "BARYCENTER");
        assert_eq!(c(&red, "TYPE"), "VELOCITY");
        assert_eq!(c(&red, "DOPPLERDEF"), "OPTICAL");
        assert_eq!(c(&red, "LOLIMIT"), "200.0");
        assert_eq!(c(&red, "HILIMIT"), "2300.0");
        assert_eq!(c(&red, "REDSHIFT"), "300.0");
        assert_eq!(c(&red, "RESOLUTION"), "0.7");
        assert_eq!(c(&red, "PIXSIZE"), "0.3");
    }
}

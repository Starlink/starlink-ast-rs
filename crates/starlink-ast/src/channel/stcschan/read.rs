// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The first pass of the STC-S reader: the words of a description become a
//! KeyMap of properties.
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

// C: stcschan.c `ReadProps` (3547-4847), `ReadSpaceArgs` (4848-5352) and
// `SpaceId` (5749-5833).

use super::super::base::ChannelBase;
use super::StcsChan;
use super::words::WordContext;
use crate::attributes::sscanf;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::frames::{Frame, TimeFrame, TimeSystem};
use crate::keymap::KeyMap;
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
    // C declares POSITION_INTERVAL but never assigns it to look_for; a
    // PositionInterval is read by `read_space_args`.
    #[allow(dead_code)]
    PositionInterval,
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
                let space = spaceid.expect("a flavour is looked for only in a space sub-phrase");
                // The context is not yet done, so `word` is not `None`.
                word = read_space_args(
                    base,
                    word.unwrap_or_default(),
                    space,
                    naxes,
                    &mut con,
                    &mut props,
                )?;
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
                        return Err(badin(format!(
                            "astRead(StcsChan): Unsupported units ({}) for the {} sub-phrase \
                             within an STC-S description: '{}'.",
                            shown(&word),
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
            }

            // C 4815: C has no state for POSITION_INTERVAL, so it falls to
            // the report of an unknown look_for value.
            LookFor::PositionInterval => {
                return Err(AstError::new(
                    ErrorCode::Inter,
                    format!(
                        "astRead(StcsChan): Illegal look_for value ({}) encountered \
                         (internal AST programming error).",
                        look_for as i32
                    ),
                ));
            }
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
/// Returns the first word after the arguments.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for an argument that is not what the region needs,
/// a Convex region, or a compound region with the wrong number of argument
/// regions.
// C: stcschan.c `ReadSpaceArgs`.
pub(super) fn read_space_args(
    base: &mut ChannelBase,
    word: String,
    spaceid: SpaceId,
    naxes: usize,
    con: &mut WordContext,
    props: &mut KeyMap,
) -> AstResult<Option<String>> {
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
            // C 5245: the argument list is enclosed in parentheses.
            if !word.starts_with('(') {
                return Err(badin(format!(
                    "astRead(StcsChan): Expected an opening parenthesis but found '{word}' \
                     in an STC-S description: '{}'.",
                    con.fragment()
                )));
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
                    return Err(badin(format!(
                        "astRead(StcsChan): Expected a CoordinateArea or a closing \
                         parenthesis but found '{word}' in an STC-S description: '{}'.",
                        con.fragment()
                    )));
                };

                let mut new_props = KeyMap::new();
                new_props.put_0c("ID", &word, None)?;
                nreg += 1;
                let key = format!("REGION{nreg}");

                word = next_space_word(con, base)?;
                word = read_space_args(base, word, new_spaceid, naxes, con, &mut new_props)?
                    .unwrap_or_default();
                props.put_0a(&key, AnyObject::KeyMap(Box::new(new_props)), None)?;
            }

            props.put_0i("NREG", nreg, None)?;

            // C 5305.
            match spaceid {
                SpaceId::Union if nreg < 2 => {
                    return Err(badin(format!(
                        "astRead(StcsChan): Less than two CoordinateAreas found within a \
                         'Union' element in an STC-S description: '{}'.",
                        con.fragment()
                    )));
                }
                SpaceId::Intersection if nreg < 2 => {
                    return Err(badin(format!(
                        "astRead(StcsChan): Less than two CoordinateAreas found within an \
                         'Intersection' element in an STC-S description: '{}'.",
                        con.fragment()
                    )));
                }
                SpaceId::Difference if nreg != 2 => {
                    return Err(badin(format!(
                        "astRead(StcsChan): {nreg} CoordinateArea(s) found within a \
                         'Difference' element in an STC-S description: '{}'.",
                        con.fragment()
                    )));
                }
                SpaceId::Not if nreg != 1 => {
                    return Err(badin(format!(
                        "astRead(StcsChan): {nreg} CoordinateAreas found within a 'Not' \
                         element in an STC-S description: '{}'.",
                        con.fragment()
                    )));
                }
                _ => {}
            }
        }
    }

    Ok(Some(word))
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

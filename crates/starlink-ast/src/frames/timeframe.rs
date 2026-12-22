// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The time coordinate frame (TimeFrame).

use crate::constants::BAD_VALUE;
use crate::coords::PointSet;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{DynFrame, FieldSplit, Frame};
use crate::mappings::helpers::is_c_bad;
use crate::mappings::helpers::{ast_equals, is_bad};
use crate::mappings::{
    CmpMap, Composition, DynMapping, Mapping, ShiftMap, TimeCvtType, TimeMap, UnitMap,
};
use crate::serial::{Node, NodeValue, Serializable};

// ---------------------------------------------------------------------------
// TimeSystem — time coordinate system type
// ---------------------------------------------------------------------------

/// Time coordinate system type.
///
/// Each variant corresponds to a way of expressing a time coordinate value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeSystem {
    /// Modified Julian Date (days).
    Mjd,
    /// Julian Date (days).
    Jd,
    /// Julian Epoch (years).
    Jepoch,
    /// Besselian Epoch (years).
    Bepoch,
}

impl TimeSystem {
    /// Return the canonical string representation.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Mjd => "MJD",
            Self::Jd => "JD",
            Self::Jepoch => "JEPOCH",
            Self::Bepoch => "BEPOCH",
        }
    }

    /// Parse a time system name, ignoring case.
    ///
    /// Accepts the names [`as_str`](Self::as_str) gives and each System's
    /// descriptive name ([`label`](Self::label), such as
    /// `"Modified Julian Date"`), as whole names; trailing white space is
    /// ignored.
    // C: timeframe.c `SystemCode`, which matches with `astChrMatch`.
    pub fn parse(s: &str) -> Option<Self> {
        match crate::mappings::helpers::chr_match_key(s).as_str() {
            "MJD" | "MODIFIED JULIAN DATE" => Some(Self::Mjd),
            "JD" | "JULIAN DATE" => Some(Self::Jd),
            "JEPOCH" | "JULIAN EPOCH" => Some(Self::Jepoch),
            "BEPOCH" | "BESSELIAN EPOCH" => Some(Self::Bepoch),
            _ => None,
        }
    }

    /// Default units for this time system.
    pub fn default_units(&self) -> &'static str {
        match self {
            Self::Mjd | Self::Jd => "d",
            Self::Jepoch | Self::Bepoch => "yr",
        }
    }

    /// Human-readable label for this system.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Mjd => "Modified Julian Date",
            Self::Jd => "Julian Date",
            Self::Jepoch => "Julian Epoch",
            Self::Bepoch => "Besselian Epoch",
        }
    }
}

// ---------------------------------------------------------------------------
// TimeScale — time scale
// ---------------------------------------------------------------------------

/// Time scale for time coordinate frames.
///
/// The first group (UT1, GMST, LAST, LMST) defines time in terms of
/// the orientation of the earth. The second group (TAI, UTC, TT, TDB,
/// TCB, TCG, LT) defines time in terms of atomic processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeScale {
    /// International Atomic Time.
    Tai,
    /// Coordinated Universal Time.
    Utc,
    /// Universal Time (UT1).
    Ut1,
    /// Greenwich Mean Sidereal Time.
    Gmst,
    /// Local Apparent Sidereal Time.
    Last,
    /// Local Mean Sidereal Time.
    Lmst,
    /// Terrestrial Time.
    Tt,
    /// Barycentric Dynamical Time.
    Tdb,
    /// Barycentric Coordinate Time.
    Tcb,
    /// Geocentric Coordinate Time.
    Tcg,
    /// Local Time (UTC + offset).
    Lt,
}

impl TimeScale {
    /// Return the canonical string representation.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Tai => "TAI",
            Self::Utc => "UTC",
            Self::Ut1 => "UT1",
            Self::Gmst => "GMST",
            Self::Last => "LAST",
            Self::Lmst => "LMST",
            Self::Tt => "TT",
            Self::Tdb => "TDB",
            Self::Tcb => "TCB",
            Self::Tcg => "TCG",
            Self::Lt => "LT",
        }
    }

    /// Parse a time scale name, the one [`as_str`](Self::as_str) gives,
    /// ignoring case and trailing white space.
    // C: timeframe.c `TimeScaleCode`, which matches with `astChrMatch`.
    pub fn parse(s: &str) -> Option<Self> {
        match crate::mappings::helpers::chr_match_key(s).as_str() {
            "TAI" => Some(Self::Tai),
            "UTC" => Some(Self::Utc),
            "UT1" => Some(Self::Ut1),
            "GMST" => Some(Self::Gmst),
            "LAST" => Some(Self::Last),
            "LMST" => Some(Self::Lmst),
            "TT" => Some(Self::Tt),
            "TDB" => Some(Self::Tdb),
            "TCB" => Some(Self::Tcb),
            "TCG" => Some(Self::Tcg),
            "LT" => Some(Self::Lt),
            _ => None,
        }
    }

    /// Whether this timescale is in the "earth rotation" group
    /// (requires DUT1 for conversion to/from the atomic group).
    pub fn is_earth_rotation(&self) -> bool {
        matches!(self, Self::Ut1 | Self::Gmst | Self::Last | Self::Lmst)
    }

    /// Whether converting to this timescale depends on the observer's
    /// position (timeframe.c `CLOCK_SCALE`).
    pub(crate) fn is_clock_scale(&self) -> bool {
        matches!(self, Self::Lmst | Self::Last | Self::Tdb | Self::Tcb)
    }

    /// Whether converting to this timescale needs DUT1
    /// (timeframe.c `DUT1_SCALE`).
    pub(crate) fn is_dut1_scale(&self) -> bool {
        matches!(self, Self::Lmst | Self::Last | Self::Gmst | Self::Ut1)
    }

    /// The group of timescales this one is in, of the three between which
    /// conversion needs DTAI (timeframe.c `DTAI_SCALE`).
    pub(crate) fn dtai_group(&self) -> u8 {
        match self {
            Self::Lmst | Self::Last | Self::Gmst | Self::Ut1 | Self::Utc | Self::Lt => 1,
            Self::Tai | Self::Tt => 2,
            _ => 3,
        }
    }

    /// Whether converting to UTC needs LTOffset (timeframe.c
    /// `LTOFFSET_SCALE`).
    pub(crate) fn is_ltoffset_scale(&self) -> bool {
        matches!(self, Self::Lt)
    }
}

/// Whether two DTAI values are the same, as C's `EQUAL( a, b, 1.0E-6 )`
/// compares them in `MakeTimeMapping`: an absolute tolerance, with the
/// unset value (bad) equal only to itself.
fn dtai_equal(a: f64, b: f64) -> bool {
    if a == BAD_VALUE || b == BAD_VALUE {
        return a == b;
    }
    (a - b).abs() <= 1.0e-6
}

// ---------------------------------------------------------------------------
// TimeFrame
// ---------------------------------------------------------------------------

/// A time coordinate system description.
///
/// A TimeFrame is a specialized form of one-dimensional Frame which
/// represents various coordinate systems used to describe positions in time.
/// It represents a moment in time as a Modified Julian Date (MJD), a Julian
/// Date (JD), a Besselian epoch or a Julian epoch, as its
/// [`system`](TimeFrame::system) gives.
/// Optionally a zero point can be set with
/// [`set_time_origin`](TimeFrame::set_time_origin), which makes the
/// TimeFrame represent time offsets from that point.
///
/// Even though JD and MJD are defined in units of days, other units can be
/// used through the [`unit`](Frame::unit), on the basis of simple scalings
/// (60 seconds = 1 minute, 60 minutes = 1 hour, 24 hours = 1 day, 365.25
/// days = 1 year).
/// Likewise, Julian epochs can be described in units other than the usual
/// years.
/// Besselian epochs are always in (tropical) years.
///
/// The [`timescale`](TimeFrame::timescale) is the physical process used to
/// define the rate of flow of time.
/// MJD, JD and Julian epoch can represent a time in any supported time
/// scale; a Besselian epoch only in TT (Terrestrial Time).
/// The time scales include universal time and sidereal time, which strictly
/// represent angles rather than time scales, but are often thought of as
/// time scales.
///
/// A value is formatted either as a plain floating point value or as a
/// Gregorian date; see [Formats](#formats).
///
/// The axis attributes of the Frame trait take axis index 1, the only axis.
/// A TimeFrame always uses active units (see
/// [`set_active_unit`](Frame::set_active_unit)), so a difference in the
/// Unit of two TimeFrames is taken into account when they are converted,
/// and changing the Unit of the current Frame of a FrameSet re-maps it
/// within the FrameSet.
/// The default [`label`](Frame::label), [`symbol`](Frame::symbol) and
/// [`unit`](Frame::unit) suit the System.
///
/// Its Domain defaults to `"TIME"`, and its Title to the System's
/// [`label`](TimeSystem::label), followed by the TimeScale in brackets when
/// that is set (with the offset from UTC for Local Time), and by
/// `"offset from <date>"` when a non-zero TimeOrigin is set and the Format
/// is not a date format, as in
/// `"Modified Julian Date [UTC] offset from 2000-01-01 12:00:00"`.
/// The Digits are ignored when a value is formatted as a date and time.
/// The observer's position ([`obs_lat`](Frame::obs_lat),
/// [`obs_lon`](Frame::obs_lon) and [`obs_alt`](Frame::obs_alt)) is used when
/// converting between some time scales (TDB, TCB, LMST and LAST).
///
/// # Attributes
///
/// In addition to the attributes common to all Frames, a TimeFrame has:
///
/// - [`align_timescale`](TimeFrame::align_timescale): time scale in which to
///   align TimeFrames.
/// - [`lt_offset`](TimeFrame::lt_offset): the offset of Local Time from
///   UTC, in hours.
/// - [`time_origin`](TimeFrame::time_origin): the zero point for TimeFrame
///   axis values.
/// - [`timescale`](TimeFrame::timescale): the time scale used by the
///   TimeFrame.
///
/// [`current_time`](TimeFrame::current_time) gives the current system time
/// as a value on the TimeFrame's axis.
///
/// # Formats
///
/// A TimeFrame [`format_str`](Frame::format_str) is either a Frame format, the default, or the `iso` syntax:
///
/// - A [Frame format](Frame::format_str) such as `"%1.7G"` formats the value as it is: an offset from the TimeOrigin in units of the Unit.
/// - A Format starting with `iso` converts the value to an absolute MJD,
///   adding the TimeOrigin, and formats it as a Gregorian date
///   `yyyy-mm-dd`.
///   A precision after it (`iso.2`) appends the time of day with that
///   many decimal places in the seconds (`iso.0` gives `hh:mm:ss`,
///   `iso.2` gives `hh:mm:ss.ss`); without one, the date is rounded to
///   the nearest day.
///   Date and time are separated by a space, or by `T` if the Format
///   ends with `T`.
///   Digits is ignored for this syntax.
///
/// # Examples
///
/// ```
/// use starlink_ast::frames::{Frame, TimeFrame, TimeSystem, TimeScale};
///
/// let mut tf = TimeFrame::new(TimeSystem::Mjd);
/// assert_eq!(tf.naxes(), 1);
/// assert_eq!(tf.system(), TimeSystem::Mjd);
/// assert_eq!(tf.timescale(), TimeScale::Tai);
/// assert_eq!(tf.domain(), "TIME");
///
/// tf.set_format_str(1, "iso.0").unwrap();
/// assert_eq!(tf.format(1, 51544.5).unwrap(), "2000-01-01 12:00:00");
/// ```
#[derive(Debug, Clone)]
pub struct TimeFrame {
    /// The Frame-class attributes.
    attrs: super::frame_attrs::FrameAttrs,
    // Frame-level attributes

    // Observer

    // TimeFrame-specific
    system: TimeSystem,
    /// Whether `system` was set explicitly (mirrors C `astTestSystem`).
    system_set: bool,
    timescale: TimeScale,
    /// Whether `timescale` was set explicitly. Mirrors `astTestTimeScale`.
    timescale_set: bool,
    time_origin: Option<f64>, // in default units for current system
    /// The Axis-class attributes of the single axis.
    axis: super::axis::Axis,
    lt_offset: Option<f64>, // Local Time offset from UTC (hours)
    align_timescale: Option<TimeScale>,
    /// AlignSystem, when set; the default is MJD (timeframe.c:2858).
    align_system: Option<TimeSystem>,
    // Match-control attributes (used by `astFindFrame` / `astMatch`).
}

impl TimeFrame {
    // Defaults of the Frame-class attributes, for the `frame_attrs_*`
    // macros.
    fn frame_default_title(&self) -> AstResult<String> {
        self.default_title()
    }
    fn frame_default_domain(&self) -> &'static str {
        "TIME"
    }
    /// The TimeOrigin as a TDB MJD when one is set, else J2000.0
    /// (timeframe.c `GetEpoch`).
    fn frame_default_epoch(&self) -> f64 {
        if self.time_origin.is_some() {
            if let Ok(mjd) = self.epoch_from_time_origin() {
                return mjd;
            }
        }
        super::frame_attrs::default_epoch_mjd()
    }
    fn frame_default_permute(&self) -> bool {
        true
    }

    /// Create a TimeFrame with `system` set as its System.
    ///
    /// Every other attribute has its default: the TimeScale is TT for a
    /// Besselian epoch and TAI otherwise, and the TimeOrigin is zero.
    /// When two TimeFrames are converted with
    /// [`convert_to`](crate::frames::FrameSearch::convert_to), account is taken of the time
    /// systems, time scales, offsets and units they represent, and of the
    /// AlignSystem and [`align_timescale`](TimeFrame::align_timescale).
    ///
    /// # Examples
    ///
    /// ```
    /// use starlink_ast::frames::{Frame, FrameSearch, TimeFrame, TimeScale, TimeSystem};
    /// use starlink_ast::mappings::Mapping;
    ///
    /// let mut mjd = TimeFrame::new(TimeSystem::Mjd);
    /// let mut jd = TimeFrame::new(TimeSystem::Jd);
    /// jd.set_timescale(TimeScale::Tai).unwrap();
    /// let conv = mjd.convert_to(&mut jd, &[]).unwrap().unwrap();
    /// let out = conv.tran1(&[51544.5], true).unwrap();
    /// assert!((out[0] - 2451545.0).abs() < 1e-9);
    /// ```
    #[doc(alias = "astTimeFrame")]
    pub fn new(system: TimeSystem) -> Self {
        let timescale = if system == TimeSystem::Bepoch {
            TimeScale::Tt
        } else {
            TimeScale::Tai
        };
        Self {
            attrs: super::frame_attrs::FrameAttrs::default(),
            // None = use the default "TIME"; mirrors astTestDomain.
            system,
            // The caller supplied an explicit System, equivalent to C
            // `astTimeFrame("System=...")` invoking astSetSystem — so
            // astTestSystem is true regardless of the value. C tracks
            // set-ness independently of the value (`this->system !=
            // AST__BADSYSTEM`, frame.c:13822); the unset default is
            // AST__MJD (timeframe.c:2911), reachable only via
            // clear_system().
            system_set: true,
            timescale,
            timescale_set: false,
            time_origin: None,
            axis: super::axis::Axis::default(),
            lt_offset: None,
            align_timescale: None,
            align_system: None,
        }
    }

    /// A TimeFrame with no attribute set: its System is MJD by default
    /// rather than by being set, so [`test_system`](TimeFrame::test_system)
    /// is false.
    #[doc(alias = "astTimeFrame")]
    pub fn unset_system() -> Self {
        Self {
            system_set: false,
            ..Self::new(TimeSystem::Mjd)
        }
    }

    /// The time system in which to align TimeFrames: the AlignSystem
    /// attribute, set or default.
    ///
    /// Default: [`TimeSystem::Mjd`].
    // C: timeframe.c `GetAlignSystem`.
    pub fn align_system(&self) -> TimeSystem {
        self.align_system.unwrap_or(TimeSystem::Mjd)
    }

    /// Set AlignSystem; see [`align_system`](TimeFrame::align_system).
    pub fn set_align_system(&mut self, sys: TimeSystem) {
        self.align_system = Some(sys);
    }

    /// Whether AlignSystem is set; see
    /// [`align_system`](TimeFrame::align_system).
    pub fn test_align_system(&self) -> bool {
        self.align_system.is_some()
    }

    /// Clear AlignSystem; see [`align_system`](TimeFrame::align_system).
    pub fn clear_align_system(&mut self) {
        self.align_system = None;
    }

    /// Clear AlignTimeScale; see
    /// [`align_timescale`](TimeFrame::align_timescale).
    pub fn clear_align_timescale(&mut self) {
        self.align_timescale = None;
    }

    /// Clear LTOffset; see [`lt_offset`](TimeFrame::lt_offset).
    pub fn clear_lt_offset(&mut self) {
        self.lt_offset = None;
    }

    /// The TimeOrigin in the current [`unit`](Frame::unit); see
    /// [`time_origin`](TimeFrame::time_origin), which gives it in the
    /// System's default unit.
    #[doc(alias = "TimeOrigin")]
    // C: timeframe.c `GetTimeOriginCur`, which is what the TimeOrigin
    // attribute reports.
    pub fn time_origin_cur(&self) -> AstResult<f64> {
        self.get_time_origin_cur()
    }

    /// Set the TimeOrigin from a value in the current
    /// [`unit`](Frame::unit); see [`time_origin`](TimeFrame::time_origin).
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Badun` when the current Unit cannot be converted to the
    ///   System's default unit.
    // C: timeframe.c:4748 (`ToUnits`), the TimeOrigin setter for a number
    // with no units.
    pub fn set_time_origin_cur(&mut self, value: f64) -> AstResult<()> {
        let def = self.system.default_units();
        let cur = self.unit_or_default().to_string();
        let Some(map) = crate::units::unit_mapper(&cur, def)? else {
            return Err(AstError::new(
                ErrorCode::Badun,
                format!(
                    "astSetTimeOrigin(TimeFrame): Cannot convert the supplied attribute value from units of {cur} to {def}."
                ),
            ));
        };
        let v = transform_scalar(map.as_ref(), value, true)?;
        self.set_time_origin(v);
        Ok(())
    }

    /// Whether the System is set; see [`system`](TimeFrame::system).
    pub fn test_system(&self) -> bool {
        self.system_set
    }

    /// Clear the System, so that it is MJD by default; see
    /// [`system`](TimeFrame::system).
    ///
    /// As with [`set_system`](TimeFrame::set_system), a set TimeOrigin is
    /// re-expressed in the new System, and the Label, Symbol and Title are
    /// cleared.
    /// If the old System was a Besselian epoch, the Unit and TimeScale are
    /// also cleared, since they are constrained while it is.
    ///
    /// # Errors
    ///
    /// Passes on any error from re-expressing the TimeOrigin.
    // C: timeframe.c `ClearSystem` and `OriginSystem`; the default System
    // is set at timeframe.c:2911.
    pub fn clear_system(&mut self) -> AstResult<()> {
        let oldsys = self.system;
        self.system = TimeSystem::Mjd;
        self.system_set = false;

        if self.system != oldsys {
            self.origin_system(oldsys)?;
            self.axis.label = None;
            self.axis.symbol = None;
            self.clear_title();
            if oldsys == TimeSystem::Bepoch {
                self.axis.unit = None;
                self.clear_timescale()?;
            }
        }
        Ok(())
    }

    /// Whether the TimeScale is set; see
    /// [`timescale`](TimeFrame::timescale).
    pub fn test_timescale(&self) -> bool {
        self.timescale_set
    }

    /// The Title, set or default; see [`Frame::title`] and, for the
    /// default, [`TimeFrame`].
    ///
    /// # Errors
    ///
    /// Passes on the error of [`Frame::title`].
    pub fn title(&self) -> AstResult<String> {
        Frame::title(self)
    }

    /// Whether the Title is set; see [`Frame::title`].
    pub fn test_title(&self) -> bool {
        self.attrs.title.is_some()
    }

    /// Clear the Title; see [`Frame::title`].
    pub fn clear_title(&mut self) {
        self.attrs.title = None;
    }

    /// Whether the TimeOrigin is set; see
    /// [`time_origin`](TimeFrame::time_origin).
    pub fn test_time_origin(&self) -> bool {
        self.time_origin.is_some()
    }

    /// Whether LTOffset is set; see [`lt_offset`](TimeFrame::lt_offset).
    pub fn test_lt_offset(&self) -> bool {
        self.lt_offset.is_some()
    }

    /// Whether AlignTimeScale is set; see
    /// [`align_timescale`](TimeFrame::align_timescale).
    pub fn test_align_timescale(&self) -> bool {
        self.align_timescale.is_some()
    }

    // --- TimeFrame-specific attributes ---

    /// The Ident, or an empty string when it is not set; see
    /// [`Frame::ident`].
    pub fn ident(&self) -> &str {
        self.attrs.ident.as_deref().unwrap_or("")
    }

    /// Set the Ident; see [`Frame::ident`].
    pub fn set_ident(&mut self, ident: impl Into<String>) {
        let s = ident.into();
        self.attrs.ident = Some(s);
    }

    /// The time coordinate system: the System attribute, set or default.
    ///
    /// The systems, with the default Unit of each in parentheses, are
    /// [`Mjd`](TimeSystem::Mjd), Modified Julian Date (d);
    /// [`Jd`](TimeSystem::Jd), Julian Date (d);
    /// [`Jepoch`](TimeSystem::Jepoch), Julian epoch (yr); and
    /// [`Bepoch`](TimeSystem::Bepoch), Besselian epoch (yr).
    /// Other units are allowed for all but a Besselian epoch, converted by
    /// simple scaling (1 yr = 365.25 d, 1 d = 24 h, 1 h = 60 min,
    /// 1 min = 60 s).
    /// Besselian epochs use tropical years of 365.2422 days, so selecting
    /// one sets the Unit to `"yr"` and the TimeScale to TT, and a later
    /// change of either is an error.
    /// [`TimeSystem::parse`] reads a System name.
    ///
    /// Default: [`TimeSystem::Mjd`].
    pub fn system(&self) -> TimeSystem {
        self.system
    }

    /// Set the System; see [`system`](TimeFrame::system).
    ///
    /// The TimeOrigin records an absolute instant, so a set TimeOrigin is
    /// re-expressed in the new System.
    /// A Besselian epoch first sets the Unit to `"yr"` and the TimeScale to
    /// TT, so the TimeOrigin is first brought onto TT in the old System.
    /// A change of System clears the Label, Symbol and Title, whose defaults
    /// depend on it.
    ///
    /// # Errors
    ///
    /// Passes on any error from setting the Unit or TimeScale, or from
    /// re-expressing the TimeOrigin.
    // C: timeframe.c `SetSystem` and `OriginSystem`.
    pub fn set_system(&mut self, sys: TimeSystem) -> AstResult<()> {
        // Besselian epoch is defined in terms of TT and is always expressed in
        // years; set those before changing the system (C SetSystem).
        if sys == TimeSystem::Bepoch {
            Frame::set_unit(self, 1, "yr")?;
            self.set_timescale(TimeScale::Tt)?;
        }

        let oldsys = self.system;
        self.system = sys;
        self.system_set = true;

        if oldsys != sys {
            // Re-express the stored origin from the old system to the new one.
            self.origin_system(oldsys)?;
            // Attributes with System-specific defaults (timeframe.c:4844).
            self.axis.label = None;
            self.axis.symbol = None;
            self.clear_title();
        }
        Ok(())
    }

    /// The time scale to which the axis values refer: the TimeScale
    /// attribute, set or default.
    ///
    /// The time scales are the [`TimeScale`] variants: TAI, UTC, UT1, GMST,
    /// LAST, LMST, TT, TDB, TCB, TCG and LT, Local Time, whose offset from
    /// UTC is the [`lt_offset`](TimeFrame::lt_offset).
    /// [`TimeScale::parse`] reads a name.
    ///
    /// The time scales fall into two groups.
    /// UT1, GMST, LAST and LMST define time by the orientation of the Earth;
    /// the others define it by an atomic process.
    /// Since the rate of rotation of the Earth varies unpredictably,
    /// converting between time scales in different groups relies on the
    /// [`dut1`](Frame::dut1), the difference between UT1 and UTC in seconds,
    /// which defaults to zero.
    ///
    /// UTC should ideally be expressed with separate hours, minutes and
    /// seconds fields if leap seconds are to be taken into account.
    /// A TimeFrame represents each moment by one floating point number, so a
    /// UTC time within a leap second is ambiguous, and converting it to
    /// another time scale may be in error by up to one second.
    ///
    /// Default: TT when the System is a Besselian epoch, else TAI.
    #[doc(alias = "TimeScale")]
    pub fn timescale(&self) -> TimeScale {
        self.timescale
    }

    /// Set the TimeScale; see [`timescale`](TimeFrame::timescale).
    ///
    /// The TimeOrigin records an absolute instant, so a set TimeOrigin is
    /// re-expressed from the current time scale to `ts`.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Attin` when the System is a Besselian epoch, which is
    ///   defined in terms of TT, and `ts` is not TT.
    /// - Passes on any error from re-expressing the TimeOrigin.
    // C: timeframe.c `SetTimeScale` and `OriginScale`.
    pub fn set_timescale(&mut self, ts: TimeScale) -> AstResult<()> {
        if self.system == TimeSystem::Bepoch && ts != TimeScale::Tt {
            return Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetTimeScale(TimeFrame): Supplied TimeScale ({}) cannot be used \
                     because the TimeFrame represents Besselian Epoch which is defined in \
                     terms of TT.",
                    ts.as_str()
                ),
            ));
        }
        self.origin_scale(ts)?;
        self.timescale = ts;
        self.timescale_set = true;
        Ok(())
    }

    /// Clear the TimeScale; see [`timescale`](TimeFrame::timescale).
    ///
    /// Unless the System is a Besselian epoch, a set TimeOrigin is first
    /// re-expressed in TAI, the default.
    ///
    /// # Errors
    ///
    /// Passes on any error from re-expressing the TimeOrigin.
    // C: timeframe.c `ClearTimeScale`.
    pub fn clear_timescale(&mut self) -> AstResult<()> {
        if self.system != TimeSystem::Bepoch {
            self.origin_scale(TimeScale::Tai)?;
        }
        self.timescale = if self.system == TimeSystem::Bepoch {
            TimeScale::Tt
        } else {
            TimeScale::Tai
        };
        self.timescale_set = false;
        Ok(())
    }

    /// The time scale in which to align TimeFrames: the AlignTimeScale
    /// attribute, set or default.
    ///
    /// Controls how a TimeFrame behaves as the template of
    /// [`find_frame_template`](crate::frames::FrameSearch::find_frame_template) or
    /// [`convert_to`](crate::frames::FrameSearch::convert_to) when matched against another
    /// TimeFrame.
    /// The Mapping found between two TimeFrames is made of these steps, in
    /// order:
    ///
    /// 1. from the target's System to the
    ///    [`align_system`](TimeFrame::align_system);
    /// 2. from the target's time scale to the AlignTimeScale;
    /// 3. from the AlignTimeScale to the template's time scale;
    /// 4. from the AlignSystem to the template's System.
    ///
    /// Default: UT1 when the [`timescale`](TimeFrame::timescale) is UT1,
    /// GMST, LMST or LAST, else TAI.
    #[doc(alias = "AlignTimeScale")]
    pub fn align_timescale(&self) -> TimeScale {
        self.align_timescale.unwrap_or_else(|| {
            if self.timescale.is_earth_rotation() {
                TimeScale::Ut1
            } else {
                TimeScale::Tai
            }
        })
    }

    /// Set AlignTimeScale; see
    /// [`align_timescale`](TimeFrame::align_timescale).
    pub fn set_align_timescale(&mut self, ts: TimeScale) {
        self.align_timescale = Some(ts);
    }

    /// The current system time, as a value on this TimeFrame's axis.
    ///
    /// The value is to be read with the TimeFrame's attributes: its System,
    /// TimeOrigin, LTOffset, TimeScale and Unit.
    /// The system clock is taken to count SI seconds since 1970-01-01
    /// 00:00:00 UTC, as POSIX defines it, to a resolution of one second, so
    /// the value changes once a second.
    /// Any inaccuracy in the system clock is reflected in the value.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Incts` when UTC cannot be converted to the
    ///   TimeFrame's TimeScale.
    /// - Passes on the error of [`Frame::unit`].
    #[doc(alias = "astCurrentTime")]
    // C: timeframe.c `CurrentTime`, which reads `time()`.
    pub fn current_time(&self) -> AstResult<f64> {
        // C takes `difftime( time( NULL ), 0 )`, whole seconds since 1970.
        self.time_at_unix_seconds(crate::clock::since_unix_epoch().as_secs() as f64)
    }

    /// The value on this TimeFrame's axis of `systime` UTC seconds since
    /// 1970, as `astCurrentTime` converts the clock: through `MakeMap` from
    /// an MJD in seconds about the Unix epoch, MJD 40587 (timeframe.c).
    pub(crate) fn time_at_unix_seconds(&self, systime: f64) -> AstResult<f64> {
        const UNIX_EPOCH: f64 = 40587.0;
        let unit = Frame::unit(self, 1)?;
        let map = self
            .make_map(
                TimeSystem::Mjd,
                self.system(),
                TimeScale::Utc,
                self.timescale(),
                UNIX_EPOCH,
                self.time_origin(),
                "s",
                &unit,
            )
            .map_err(|_| {
                AstError::new(
                    ErrorCode::Incts,
                    format!(
                        "astCurrentTime(TimeFrame): Cannot convert the current system \
                         time to the required timescale ({}).",
                        self.timescale().as_str()
                    ),
                )
            })?;
        transform_scalar(map.as_ref(), systime, true)
    }

    /// The zero point for TimeFrame axis values: the TimeOrigin attribute,
    /// set or default, in the System's default unit (days for MJD and JD,
    /// years for the epochs), whatever the current Unit.
    ///
    /// The origin from which all time values are measured.
    /// The default, zero, makes the TimeFrame describe absolute time values
    /// in its [`system`](TimeFrame::system); a TimeFrame describing elapsed
    /// time since some origin has TimeOrigin set to that origin.
    /// The stored value is converted whenever the System or TimeScale
    /// changes, so that it keeps referring to the same moment in time.
    /// [`time_origin_cur`](TimeFrame::time_origin_cur) gives it in the
    /// current [`unit`](Frame::unit).
    ///
    /// Default: 0.
    #[doc(alias = "TimeOrigin")]
    pub fn time_origin(&self) -> f64 {
        self.time_origin.unwrap_or(0.0)
    }

    /// Set the TimeOrigin, in the System's default unit; see
    /// [`time_origin`](TimeFrame::time_origin).
    pub fn set_time_origin(&mut self, origin: f64) {
        self.time_origin = Some(origin);
    }

    /// Clear the TimeOrigin; see [`time_origin`](TimeFrame::time_origin).
    pub fn clear_time_origin(&mut self) {
        self.time_origin = None;
    }

    /// The Axis-class attributes of the single axis, after checking the
    /// 1-based `axis`.
    fn ax(&self, axis: usize) -> AstResult<&super::axis::Axis> {
        super::frame_attrs::validate_axis(axis, 1)?;
        Ok(&self.axis)
    }

    /// The Axis-class attributes of the single axis, to change.
    fn ax_mut(&mut self, axis: usize) -> AstResult<&mut super::axis::Axis> {
        super::frame_attrs::validate_axis(axis, 1)?;
        Ok(&mut self.axis)
    }

    /// The axis Unit: the one set, or the System's default unit.
    pub fn unit_or_default(&self) -> &str {
        self.axis
            .unit
            .as_deref()
            .unwrap_or(self.system.default_units())
    }

    /// The Format that has been set, or `""`, which no date format matches,
    /// as the numeric default C would report does not.
    fn set_format(&self) -> &str {
        self.axis.format.as_deref().unwrap_or("")
    }

    /// The axis label. Mirrors C `GetLabel` (timeframe.c:2579): a date Format
    /// overrides the system label with `"Date/Time"` (when a time field is
    /// present) or `"Date"` (date only); otherwise the system label is used,
    /// and — when a non-zero TimeOrigin is set — the origin is appended as an
    /// absolute `iso.0` date/time (` offset from <date>`, with a trailing
    /// ` 00:00:00` time-of-day stripped). A Local Time timescale appends the
    /// `(UTC±offset)` suffix.
    fn default_axis_label(&self) -> AstResult<String> {
        let (is_date, ndp, _sep) = date_format(self.set_format());
        let mut result = if is_date {
            if ndp >= 0 {
                "Date/Time".to_string()
            } else {
                "Date".to_string()
            }
        } else {
            self.system.label().to_string()
        };

        // Append the TimeOrigin offset as an absolute iso.0 date/time when a
        // non-zero origin is set (C timeframe.c:2670-2699).
        if !is_date && self.time_origin() != 0.0 {
            if let Ok(mut date) = self.format_iso0_zero() {
                // Strip a trailing "00:00:00" time-of-day, keeping the space
                // that precedes it — C only nulls the last 8 characters
                // (timeframe.c:2696-2698).
                if let Some(stripped) = date.strip_suffix("00:00:00") {
                    date = stripped.to_string();
                }
                result.push_str(" offset from ");
                result.push_str(&date);
            }
        }
        if !is_date {
            result = super::frame_attrs::relabel_for_unit(
                result,
                self.system.default_units(),
                self.axis.unit.as_deref(),
            )?;
        }

        // Local Time, whatever the label (C timeframe.c:2726-2734): indicate the offset from UTC (C timeframe.c:2726-2734).
        if self.timescale == TimeScale::Lt {
            let ltoff = self.lt_offset();
            if ltoff >= 0.0 {
                result = format!("{result} (UTC+{})", fmt_g(ltoff));
            } else {
                result = format!("{result} (UTC-{})", fmt_g(-ltoff));
            }
        }

        Ok(result)
    }

    /// The offset from UTC to Local Time, in hours: the LTOffset attribute,
    /// set or default.
    ///
    /// Fractional hours are allowed.
    /// It is positive for time zones east of Greenwich, and is used as
    /// given, with no correction for daylight saving.
    /// It applies to the Local Time time scale, [`TimeScale::Lt`].
    ///
    /// Default: 0.
    #[doc(alias = "LTOffset")]
    pub fn lt_offset(&self) -> f64 {
        self.lt_offset.unwrap_or(0.0)
    }

    /// Set LTOffset, in hours; see [`lt_offset`](TimeFrame::lt_offset).
    pub fn set_lt_offset(&mut self, hours: f64) {
        self.lt_offset = Some(hours);
    }

    /// The Epoch, set or default, as a TDB Modified Julian Date; see
    /// [`Frame::epoch_mjd`].
    ///
    /// A time axis is not characterized by one Epoch, so a TimeFrame makes
    /// no use of it, though user code may use it for a "typical" time.
    ///
    /// Default: the TimeOrigin as a TDB MJD when a TimeOrigin is set, else
    /// J2000.0 (MJD 51544.5).
    /// For a time scale defined by the Earth's rotation, the conversion
    /// takes UT1 as UTC, since the default is not critical and DUT1 may be
    /// unknown.
    // C: timeframe.c `GetEpoch` (2458).
    pub fn epoch_mjd(&self) -> f64 {
        if let Some(e) = self.attrs.epoch {
            return e;
        }
        if self.time_origin.is_some() {
            if let Ok(mjd) = self.epoch_from_time_origin() {
                return mjd;
            }
        }
        51544.5
    }

    /// Convert the set TimeOrigin to an absolute TDB MJD. Mirrors the
    /// TimeOrigin branch of C `GetEpoch` (timeframe.c:2521-2568).
    ///
    /// The conversion maps are built with *zero* offsets (the TimeOrigin is
    /// the absolute value being transformed, not an axis offset), matching
    /// the `MakeMap(..., 0.0, 0.0, ...)` calls in C.
    fn epoch_from_time_origin(&self) -> AstResult<f64> {
        let origin = self.time_origin();
        let mut sys = self.system;
        let mut ts = self.timescale;
        let mut u = sys.default_units();

        // Epoch is a TDB value. For an Earth-rotation timescale C maps the
        // origin to UT1, meaning to treat UT1 as UTC for the step to TDB,
        // but then converts the raw TimeOrigin, not the UT1 value, with the
        // Mapping from a UTC MJD in days (timeframe.c:2539-2560). The port
        // does the same, so only a failure to make the UT1 Mapping matters.
        if ts.is_earth_rotation() {
            self.make_map(sys, TimeSystem::Mjd, ts, TimeScale::Ut1, 0.0, 0.0, u, "d")?;
            ts = TimeScale::Utc;
            sys = TimeSystem::Mjd;
            u = "d";
        }

        let map = self.make_map(sys, TimeSystem::Mjd, ts, TimeScale::Tdb, 0.0, 0.0, u, "d")?;
        transform_scalar(map.as_ref(), origin, true)
    }

    /// The Epoch as a decimal year: Besselian before 1984, Julian from
    /// then on; see [`epoch_mjd`](TimeFrame::epoch_mjd).
    // C: frame.c `Dump`.
    pub fn epoch_year(&self) -> f64 {
        let mjd = self.epoch_mjd();
        if mjd < crate::pal::epj2d(1984.0) {
            crate::pal::epb(mjd)
        } else {
            crate::pal::epj(mjd)
        }
    }

    /// Whether the Epoch is set; see [`epoch_mjd`](TimeFrame::epoch_mjd).
    pub fn test_epoch(&self) -> bool {
        self.attrs.epoch.is_some()
    }

    /// Set the Epoch as a TDB Modified Julian Date; see
    /// [`epoch_mjd`](TimeFrame::epoch_mjd).
    /// `BAD_VALUE` clears it.
    pub fn set_epoch_mjd(&mut self, mjd: f64) {
        // A bad Epoch is no Epoch (frame.c `TestEpoch` is `!= AST__BAD`).
        self.attrs.epoch = (mjd != crate::constants::BAD_VALUE).then_some(mjd);
    }

    /// Set the Epoch from a decimal year, Besselian before 1984 and Julian
    /// from then on; see [`epoch_mjd`](TimeFrame::epoch_mjd).
    pub fn set_epoch_year(&mut self, year: f64) {
        self.attrs.epoch = Some(crate::frames::date_time::year_to_mjd_iau1984(year));
    }

    /// Set the Title; see [`Frame::title`].
    pub fn set_title(&mut self, title: &str) {
        self.attrs.title = Some(title.to_string());
    }

    /// Set the Domain, removing white space and upper-casing letters; see
    /// [`Frame::domain`].
    pub fn set_domain(&mut self, domain: &str) {
        self.attrs.domain = Some(super::frame_attrs::clean_domain(domain));
    }

    /// Whether the Domain is set; see [`Frame::domain`].
    pub fn test_domain(&self) -> bool {
        self.attrs.domain.is_some()
    }

    /// Clear the Domain, so that it is `"TIME"` by default; see
    /// [`Frame::domain`].
    pub fn clear_domain(&mut self) {
        self.attrs.domain = None;
    }

    /// Set ObsLat, in radians; see [`Frame::obs_lat`].
    pub fn set_obs_lat(&mut self, lat: f64) {
        self.attrs.obs_lat = Some(lat);
    }

    /// Set ObsLon, in radians; see [`Frame::obs_lon`].
    pub fn set_obs_lon(&mut self, lon: f64) {
        self.attrs.obs_lon = Some(lon);
    }

    /// Set ObsAlt, in meters; see [`Frame::obs_alt`].
    pub fn set_obs_alt(&mut self, alt: f64) {
        self.attrs.obs_alt = Some(alt);
    }

    /// The Dut1, UT1-UTC in seconds, or 0 when it is not set; see
    /// [`Frame::dut1`].
    pub fn get_dut1(&self) -> f64 {
        self.attrs.dut1.unwrap_or(0.0)
    }

    /// Set the Dut1, in seconds; see [`Frame::dut1`].
    pub fn set_dut1(&mut self, dut1: f64) {
        self.attrs.dut1 = Some(dut1);
    }

    /// The Dtai, TAI-UTC in seconds, or `BAD_VALUE` when it is not set; see
    /// [`Frame::dtai`].
    pub fn get_dtai(&self) -> f64 {
        self.attrs.dtai.unwrap_or(BAD_VALUE)
    }

    /// Set the Dtai, in seconds; see [`Frame::dtai`].
    pub fn set_dtai(&mut self, dtai: f64) {
        self.attrs.dtai = Some(dtai);
    }

    // --- Serialization helpers ---

    /// Return the default title: "SystemLabel [TimeScale]".
    fn default_title(&self) -> AstResult<String> {
        // Mirrors C `GetTitle` (timeframe.c:3107). Start with the system
        // label (already capitalized), append the timescale in brackets when
        // it is *set* (and the system is not BEPOCH, which is TT-only), and
        // append the origin as an absolute iso.0 date/time when a non-zero
        // TimeOrigin is set and the Format is not itself a date string.
        let mut title = self.system.label().to_string();

        if self.system != TimeSystem::Bepoch && self.timescale_set {
            title.push_str(" [");
            title.push_str(self.timescale.as_str());
            // For Local Time, include the offset from UTC.
            if self.timescale == TimeScale::Lt {
                let ltoff = self.lt_offset();
                if ltoff >= 0.0 {
                    title.push_str(&format!(" (UTC+{})", fmt_g(ltoff)));
                } else {
                    title.push_str(&format!(" (UTC-{})", fmt_g(-ltoff)));
                }
            }
            title.push(']');
        }

        // Append "offset from <date>" when a non-zero origin is set and the
        // Format does not already render an (absolute) date string.
        let orig = self.get_time_origin_cur()?;
        if orig != 0.0 && !date_format(self.set_format()).0 {
            // Format the origin (axis value 0.0) as an absolute iso.0 time.
            if let Ok(date) = self.format_iso0_zero() {
                title.push_str(" offset from ");
                title.push_str(&date);
            }
        }

        Ok(title)
    }

    /// The TimeOrigin expressed in the current axis units. Mirrors C
    /// `GetTimeOriginCur` (timeframe.c): the stored origin (in the system's
    /// default units) converted to the per-instance Unit.
    fn get_time_origin_cur(&self) -> AstResult<f64> {
        let result = self.time_origin();
        if result == 0.0 {
            return Ok(result);
        }
        let def = self.system.default_units();
        let cur = self.unit_or_default();
        if cur == def {
            return Ok(result);
        }
        Ok(match crate::units::unit_mapper(def, cur)? {
            Some(map) => transform_scalar(map.as_ref(), result, true).unwrap_or(result),
            None => result,
        })
    }

    /// Format the axis value 0.0 (i.e. the TimeOrigin) as an absolute
    /// `iso.0` date/time string, regardless of the frame's own Format.
    /// Mirrors C `GetTitle`'s temporary `astSetFormat(this, 0, "iso.0")`.
    ///
    /// `iso.0` has `ndp == 0`, so a time field is shown and the MJD is *not*
    /// rounded to the nearest day (rounding only happens for date-only
    /// formats with `ndp < 0`).
    fn format_iso0_zero(&self) -> AstResult<String> {
        let mjd = self.value_to_mjd(0.0)?;
        // A time outside the calendar has no date, and is formatted as a bad
        // value is.
        let Some((iy, im, id, fd)) = mjd
            .is_finite()
            .then(|| crate::pal::djcl(mjd).ok())
            .flatten()
        else {
            return Ok("<bad>".to_string());
        };
        let (_sign, ihmsf) = crate::pal::dd2tf(0, fd);
        Ok(format!(
            "{iy:4}-{im:02}-{id:02} {:02}:{:02}:{:02}",
            ihmsf[0], ihmsf[1], ihmsf[2]
        ))
    }

    // --- Conversion helpers ---

    /// Convert a time_origin value from the given system to MJD.
    ///
    /// This mirrors the C `ToMJD` function.
    fn to_mjd(system: TimeSystem, val: f64) -> f64 {
        if is_bad(val) {
            return BAD_VALUE;
        }
        match system {
            TimeSystem::Mjd => val,
            TimeSystem::Jd => {
                // JD -> MJD: subtract 2400000.5
                val - 2_400_000.5
            }
            TimeSystem::Jepoch => {
                // Julian epoch to MJD via PAL
                crate::pal::epj2d(val)
            }
            TimeSystem::Bepoch => {
                // Besselian epoch to MJD via PAL
                crate::pal::epb2d(val)
            }
        }
    }

    /// Re-express the stored `TimeOrigin` from the current timescale into
    /// `newts`. Mirrors C `OriginScale` (timeframe.c:4258).
    ///
    /// Called *before* the new timescale is stored, so the current
    /// `self.timescale` is the timescale the origin currently refers to. A
    /// no-op when no origin is set or the timescale is unchanged.
    fn origin_scale(&mut self, newts: TimeScale) -> AstResult<()> {
        let Some(oldval) = self.time_origin else {
            return Ok(());
        };
        let oldts = self.timescale;
        if newts == oldts {
            return Ok(());
        }
        let sys = self.system;
        let u = sys.default_units();
        let map = self.make_map(sys, sys, oldts, newts, 0.0, 0.0, u, u)?;
        self.time_origin = Some(transform_scalar(map.as_ref(), oldval, true)?);
        Ok(())
    }

    /// Re-express the stored `TimeOrigin` from `oldsys` into the current
    /// system. Mirrors C `OriginSystem` (timeframe.c:4347).
    ///
    /// Called *after* `self.system` has been updated to the new system. A
    /// no-op when no origin is set or the system is unchanged.
    fn origin_system(&mut self, oldsys: TimeSystem) -> AstResult<()> {
        let Some(oldval) = self.time_origin else {
            return Ok(());
        };
        let newsys = self.system;
        if oldsys == newsys {
            return Ok(());
        }
        let ts = self.timescale;
        let oldu = oldsys.default_units();
        let newu = newsys.default_units();
        let map = self.make_map(oldsys, newsys, ts, ts, 0.0, 0.0, oldu, newu)?;
        self.time_origin = Some(transform_scalar(map.as_ref(), oldval, true)?);
        Ok(())
    }

    /// The Mapping from `self` (the target) to `result`, aligned in the
    /// AlignTimeScale of `align_frm`. A port of `MakeTimeMapping`
    /// (timeframe.c:3838): when the two Frames differ in a property that one
    /// of the conversions to or from the alignment timescale depends on (the
    /// clock position, DUT1, DTAI or LTOffset), the conversion is made in
    /// two parts, the first with the target's properties and the second
    /// with the result's. Otherwise the alignment timescale does not affect
    /// the result and one conversion, with the target's properties, is made.
    fn make_time_mapping(
        &self,
        result: &TimeFrame,
        align_frm: &TimeFrame,
    ) -> AstResult<DynMapping> {
        let (sys1, ts1, off1, u1, ltoff1) = (
            self.system,
            self.timescale,
            self.time_origin(),
            self.unit_or_default(),
            self.lt_offset(),
        );
        let (sys2, ts2, off2, u2, ltoff2) = (
            result.system,
            result.timescale,
            result.time_origin(),
            result.unit_or_default(),
            result.lt_offset(),
        );
        let align_ts = align_frm.align_timescale();

        let clkdiff = self.obs_lon() != result.obs_lon()
            || self.obs_lat() != result.obs_lat()
            || self.obs_alt() != result.obs_alt();
        let taclk = ts1.is_clock_scale() || align_ts.is_clock_scale();
        let arclk = align_ts.is_clock_scale() || ts2.is_clock_scale();
        let dut1diff = self.get_dut1() != result.get_dut1();
        let tadut = ts1.is_dut1_scale() != align_ts.is_dut1_scale();
        let ardut = align_ts.is_dut1_scale() != ts2.is_dut1_scale();
        let dtaidiff = !dtai_equal(self.get_dtai(), result.get_dtai());
        let tadtai = ts1.dtai_group() != align_ts.dtai_group();
        let ardtai = align_ts.dtai_group() != ts2.dtai_group();
        let ltodiff = ltoff1 != ltoff2;
        let talto = ts1.is_ltoffset_scale() != align_ts.is_ltoffset_scale();
        let arlto = align_ts.is_ltoffset_scale() != ts2.is_ltoffset_scale();

        if (!clkdiff || !(taclk || arclk))
            && (!ltodiff || !(talto || arlto))
            && (!dut1diff || !(tadut || ardut))
            && (!dtaidiff || !(tadtai || ardtai))
        {
            return self.make_map(sys1, sys2, ts1, ts2, off1, off2, u1, u2);
        }

        // Through MJD in the alignment timescale, with an origin equal to
        // the MJD equivalent of the target's.
        let align_off = Self::to_mjd(sys1, off1);
        let align_unit = TimeSystem::Mjd.default_units();
        let map1 = self.make_map(
            sys1,
            TimeSystem::Mjd,
            ts1,
            align_ts,
            off1,
            align_off,
            u1,
            align_unit,
        )?;
        let map2 = result.make_map(
            TimeSystem::Mjd,
            sys2,
            align_ts,
            ts2,
            align_off,
            off2,
            align_unit,
            u2,
        )?;
        let joined: DynMapping = Box::new(CmpMap::new(map1, map2, Composition::Series)?);
        joined.simplify()
    }

    /// Make a Mapping between the stated systems, timescales, origins and
    /// units. Mirrors C `timeframe.c::MakeMap` (3505).
    ///
    /// `off1`/`off2` are axis offsets in the default units of `sys1`/`sys2`.
    /// `unit1`/`unit2` are the input/output unit strings. The returned
    /// Mapping transforms a value in (`sys1`, `ts1`, `off1`, `unit1`) to one
    /// in (`sys2`, `ts2`, `off2`, `unit2`).
    ///
    /// Every timescale conversion uses the observer, DUT1, DTAI and
    /// LTOffset of `self`, as C's uses those of its `this` Frame.
    #[allow(clippy::too_many_arguments)]
    fn make_map(
        &self,
        sys1: TimeSystem,
        sys2: TimeSystem,
        ts1: TimeScale,
        ts2: TimeScale,
        off1: f64,
        off2: f64,
        unit1: &str,
        unit2: &str,
    ) -> AstResult<DynMapping> {
        let du1 = sys1.default_units();
        let du2 = sys2.default_units();

        // Simple case: same system and timescale.
        if ts1 == ts2 && sys1 == sys2 {
            // Same offset too: identity in the default units; only a unit
            // conversion (if any) remains.
            if ast_equals(off1, off2, 1.0e3) {
                if unit1 == unit2 {
                    return Ok(Box::new(UnitMap::new(1)?));
                }
                return unit_mapper_or_err(unit1, unit2);
            }

            // Offsets differ. Transform the offset difference from the
            // system default units into the output units, then apply it as
            // a ShiftMap, bracketed by an input→output unit conversion.
            let mut shift = off1 - off2;
            if du1 != unit2 {
                let umap = unit_mapper_or_err(du1, unit2)?;
                shift = transform_scalar(umap.as_ref(), shift, true)?;
            }
            let shift_map: DynMapping = Box::new(ShiftMap::new(vec![shift])?);
            if unit1 != unit2 {
                let umap = unit_mapper_or_err(unit1, unit2)?;
                return Ok(Box::new(CmpMap::new(umap, shift_map, Composition::Series)?));
            }
            return Ok(shift_map);
        }

        // Full path: input units → default-in units, TimeMap, default-out
        // units → output units.
        let umap1 = unit_mapper_or_err(unit1, du1)?;
        let umap2 = unit_mapper_or_err(du2, unit2)?;

        let mut timemap = TimeMap::new();
        let mjd_off1 = Self::to_mjd(sys1, off1);
        self.build_timemap(&mut timemap, sys1, sys2, ts1, ts2, off1, off2, mjd_off1);

        let timemap: DynMapping = if timemap.is_empty() {
            Box::new(UnitMap::new(1)?)
        } else {
            Box::new(timemap)
        };

        let chain = CmpMap::new(umap1, timemap, Composition::Series)?;
        let chain = CmpMap::new(Box::new(chain), umap2, Composition::Series)?;
        <dyn Mapping>::simplify(&chain)
    }

    /// Append the System/TimeScale conversion steps of C's `MakeMap`
    /// (timeframe.c:3600-3790) to `timemap`, using the observer, DUT1, DTAI
    /// and LTOffset of `self` throughout.
    #[allow(clippy::too_many_arguments)]
    fn build_timemap(
        &self,
        timemap: &mut TimeMap,
        sys1: TimeSystem,
        sys2: TimeSystem,
        ts1: TimeScale,
        ts2: TimeScale,
        _off1: f64,
        off2: f64,
        mjd_off1: f64,
    ) {
        let off1 = _off1;
        // Step 1: Convert source system → MJD (if needed).
        match sys1 {
            TimeSystem::Mjd => {}
            TimeSystem::Jd => timemap.add_conversion(TimeCvtType::JdToMjd, &[off1, mjd_off1]),
            TimeSystem::Jepoch => timemap.add_conversion(TimeCvtType::JepToMjd, &[off1, mjd_off1]),
            TimeSystem::Bepoch => timemap.add_conversion(TimeCvtType::BepToMjd, &[off1, mjd_off1]),
        }

        // Step 2 & 3: timescale conversion via TAI.
        if ts1 != ts2 {
            // Source-side observer (negate longitude: Frame stores +ve east,
            // TimeMap needs +ve west).
            let obs_lon = -(self.attrs.obs_lon.unwrap_or(0.0));
            let obs_lat = self.attrs.obs_lat.unwrap_or(0.0);
            let obs_alt = self.attrs.obs_alt.unwrap_or(0.0);
            let dtai = self.get_dtai();
            let args = [mjd_off1, obs_lon, obs_lat, obs_alt, dtai];
            let args_ut = [self.get_dut1()];
            let args_lt = [self.lt_offset()];
            let args_tai = [mjd_off1, dtai];

            match ts1 {
                TimeScale::Tai => {}
                TimeScale::Utc => timemap.add_conversion(TimeCvtType::UtcToTai, &args_tai),
                TimeScale::Tt => timemap.add_conversion(TimeCvtType::TtToTai, &args[..1]),
                TimeScale::Tdb => {
                    timemap.add_conversion(TimeCvtType::TdbToTt, &args);
                    timemap.add_conversion(TimeCvtType::TtToTai, &args[..1]);
                }
                TimeScale::Tcg => {
                    timemap.add_conversion(TimeCvtType::TcgToTt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::TtToTai, &args[..1]);
                }
                TimeScale::Tcb => {
                    timemap.add_conversion(TimeCvtType::TcbToTdb, &args[..1]);
                    timemap.add_conversion(TimeCvtType::TdbToTt, &args);
                    timemap.add_conversion(TimeCvtType::TtToTai, &args[..1]);
                }
                TimeScale::Lt => {
                    timemap.add_conversion(TimeCvtType::LtToUtc, &args_lt);
                    timemap.add_conversion(TimeCvtType::UtcToTai, &args_tai);
                }
                TimeScale::Ut1 => {
                    timemap.add_conversion(TimeCvtType::UtToUtc, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtcToTai, &args_tai);
                }
                TimeScale::Gmst => {
                    timemap.add_conversion(TimeCvtType::GmstToUt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::UtToUtc, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtcToTai, &args_tai);
                }
                TimeScale::Last => {
                    timemap.add_conversion(TimeCvtType::LastToLmst, &args[..3]);
                    timemap.add_conversion(TimeCvtType::LmstToGmst, &args[..3]);
                    timemap.add_conversion(TimeCvtType::GmstToUt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::UtToUtc, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtcToTai, &args_tai);
                }
                TimeScale::Lmst => {
                    timemap.add_conversion(TimeCvtType::LmstToGmst, &args[..3]);
                    timemap.add_conversion(TimeCvtType::GmstToUt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::UtToUtc, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtcToTai, &args_tai);
                }
            }

            match ts2 {
                TimeScale::Tai => {}
                TimeScale::Utc => timemap.add_conversion(TimeCvtType::TaiToUtc, &args_tai),
                TimeScale::Tt => timemap.add_conversion(TimeCvtType::TaiToTt, &args[..1]),
                TimeScale::Tdb => {
                    timemap.add_conversion(TimeCvtType::TaiToTt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::TtToTdb, &args);
                }
                TimeScale::Tcg => {
                    timemap.add_conversion(TimeCvtType::TaiToTt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::TtToTcg, &args[..1]);
                }
                TimeScale::Tcb => {
                    timemap.add_conversion(TimeCvtType::TaiToTt, &args[..1]);
                    timemap.add_conversion(TimeCvtType::TtToTdb, &args);
                    timemap.add_conversion(TimeCvtType::TdbToTcb, &args[..1]);
                }
                TimeScale::Lt => {
                    timemap.add_conversion(TimeCvtType::TaiToUtc, &args_tai);
                    timemap.add_conversion(TimeCvtType::UtcToLt, &args_lt);
                }
                TimeScale::Ut1 => {
                    timemap.add_conversion(TimeCvtType::TaiToUtc, &args_tai);
                    timemap.add_conversion(TimeCvtType::UtcToUt, &args_ut);
                }
                TimeScale::Gmst => {
                    timemap.add_conversion(TimeCvtType::TaiToUtc, &args_tai);
                    timemap.add_conversion(TimeCvtType::UtcToUt, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtToGmst, &args[..1]);
                }
                TimeScale::Last => {
                    timemap.add_conversion(TimeCvtType::TaiToUtc, &args_tai);
                    timemap.add_conversion(TimeCvtType::UtcToUt, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtToGmst, &args[..1]);
                    timemap.add_conversion(TimeCvtType::GmstToLmst, &args[..3]);
                    timemap.add_conversion(TimeCvtType::LmstToLast, &args[..3]);
                }
                TimeScale::Lmst => {
                    timemap.add_conversion(TimeCvtType::TaiToUtc, &args_tai);
                    timemap.add_conversion(TimeCvtType::UtcToUt, &args_ut);
                    timemap.add_conversion(TimeCvtType::UtToGmst, &args[..1]);
                    timemap.add_conversion(TimeCvtType::GmstToLmst, &args[..3]);
                }
            }
        }

        // Step 4: Convert MJD → target system (if needed).
        match sys2 {
            TimeSystem::Mjd => {
                if mjd_off1 != off2 {
                    timemap.add_conversion(TimeCvtType::MjdToMjd, &[mjd_off1, off2]);
                }
            }
            TimeSystem::Jd => timemap.add_conversion(TimeCvtType::MjdToJd, &[mjd_off1, off2]),
            TimeSystem::Jepoch => timemap.add_conversion(TimeCvtType::MjdToJep, &[mjd_off1, off2]),
            TimeSystem::Bepoch => timemap.add_conversion(TimeCvtType::MjdToBep, &[mjd_off1, off2]),
        }
    }

    /// Convert a coordinate `value` in this frame (its System, TimeScale,
    /// TimeOrigin and Unit) to an absolute MJD in days. Mirrors the
    /// `MakeMap(this, sys, AST__MJD, ts, ts, off, 0.0, unit, "d", ...)` call
    /// at the top of C `Format` (timeframe.c:1701).
    fn value_to_mjd(&self, value: f64) -> AstResult<f64> {
        let map = self.make_map(
            self.system,
            TimeSystem::Mjd,
            self.timescale,
            self.timescale,
            self.time_origin(),
            0.0,
            self.unit_or_default(),
            "d",
        )?;
        transform_scalar(map.as_ref(), value, true)
    }

    /// Convert an absolute MJD in days (in timescale `ts1`) to a coordinate
    /// value in this frame's System/TimeScale/TimeOrigin/Unit. Mirrors the
    /// `MakeMap(this, AST__MJD, sys, ts1, ts2, 0.0, off, "d", unit, ...)` call
    /// in C `Unformat` (timeframe.c:6241); `ts1` is TT for a Besselian-epoch
    /// input string, else the frame's own TimeScale.
    fn mjd_to_value(&self, mjd: f64, ts1: TimeScale) -> AstResult<f64> {
        let map = self.make_map(
            TimeSystem::Mjd,
            self.system,
            ts1,
            self.timescale,
            0.0,
            self.time_origin(),
            "d",
            self.unit_or_default(),
        )?;
        transform_scalar(map.as_ref(), mjd, true)
    }
}

/// Build a units-conversion Mapping or report an incompatible-units error
/// (mirrors C `astUnitMapper` returning NULL → AST__INTGES error path).
fn unit_mapper_or_err(unit1: &str, unit2: &str) -> AstResult<DynMapping> {
    crate::units::unit_mapper(unit1, unit2)?.ok_or_else(|| {
        AstError::new(
            ErrorCode::Badun,
            format!("TimeFrame: cannot convert between units \"{unit1}\" and \"{unit2}\""),
        )
    })
}

/// Format a value like C's `%g`: the shorter of `%e`/`%f` with up to 6
/// significant digits and no trailing zeros. Used for the LT offset in the
/// default Title.
fn fmt_g(v: f64) -> String {
    crate::frames::axis_format::format_value("%g", 6, v)
        .expect("%g of a double is defined and short")
}

impl TimeFrame {
    /// Check that each attribute named in `attrs` has a value set, where
    /// UseDefs is false and so its default may not be used, reporting
    /// AST__NOVAL for `purp` otherwise. Port of `VerifyAttrs`
    /// (timeframe.c:6345).
    fn verify_attrs(&self, purp: &str, attrs: &str) -> AstResult<()> {
        if self.use_defs() {
            return Ok(());
        }
        for attr in attrs.split_whitespace() {
            let (set, desc) = match attr {
                "ObsLat" => (self.attrs.obs_lat.is_some(), "observer's latitude"),
                "ObsLon" => (self.attrs.obs_lon.is_some(), "observer's longitude"),
                "ObsAlt" => (self.attrs.obs_alt.is_some(), "observer's altitude"),
                "Dtai" => (self.attrs.dtai.is_some(), "TAI-UTC correction"),
                "Dut1" => (self.attrs.dut1.is_some(), "UT1-UTC correction"),
                "TimeOrigin" => (self.time_origin.is_some(), "time offset"),
                "LTOffset" => (self.lt_offset.is_some(), "local time offset"),
                "TimeScale" => (self.timescale_set, "time scale"),
                other => unreachable!("VerifyAttrs has no attribute {other}"),
            };
            if !set {
                return Err(AstError::new(
                    ErrorCode::Noval,
                    format!(
                        "astMatch(TimeFrame): Cannot {purp}. No value has been set for the AST \
                         \"{attr}\" attribute ({desc})."
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Transform a single scalar through `map` in the given direction.
fn transform_scalar(map: &dyn Mapping, value: f64, forward: bool) -> AstResult<f64> {
    let pts = PointSet::from_rows([[value]]);
    let out = map.transform(&pts, forward)?;
    Ok(out.point(0)[0])
}

/// Read a leading floating-point number from `text`, returning the value and
/// the number of characters consumed (including leading and trailing
/// whitespace around the number). This is the numeric fallback used by
/// [`TimeFrame::unformat`], matching the parent Frame's numeric unformat.
/// Returns `(BAD_VALUE, 0)` when no number is present.
fn numeric_unformat(text: &str) -> (f64, usize) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let num_start = i;
    let mut j = i;
    if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
        j += 1;
    }
    let mut digits = 0;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
        digits += 1;
    }
    if j < bytes.len() && bytes[j] == b'.' {
        j += 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return (BAD_VALUE, 0);
    }
    if j < bytes.len() && (bytes[j] == b'e' || bytes[j] == b'E') {
        let mut k = j + 1;
        if k < bytes.len() && (bytes[k] == b'+' || bytes[k] == b'-') {
            k += 1;
        }
        let exp_start = k;
        while k < bytes.len() && bytes[k].is_ascii_digit() {
            k += 1;
        }
        if k > exp_start {
            j = k;
        }
    }
    let val = match text[num_start..j].parse::<f64>() {
        Ok(v) => v,
        Err(_) => return (BAD_VALUE, 0),
    };
    // Consume trailing whitespace, as the parent astUnformat does.
    let mut end = j;
    while end < bytes.len() && bytes[end].is_ascii_whitespace() {
        end += 1;
    }
    (val, end)
}

/// Decide whether a Format string requests a date/time rendering, and with
/// what precision and separator. Mirrors C `DateFormat` (timeframe.c:813).
///
/// Returns `(is_date, ndp, sep)`:
/// - `is_date` is true when the (whitespace-trimmed) format string begins
///   with `"iso"`.
/// - `ndp` is the number of decimal places of seconds: `-1` means a date
///   only (no time field), `>= 0` (from `"iso.N"`) means a time field with N
///   fractional-second digits.
/// - `sep` is the date/time separator: `'T'` when the format ends with a
///   `T`/`t` after `iso.N`, otherwise a space.
fn date_format(fmt: &str) -> (bool, i32, char) {
    let trimmed = fmt.trim_start();
    if !trimmed.starts_with("iso") {
        return (false, -1, ' ');
    }
    // Try to parse "iso.N" with an optional trailing separator character.
    if let Some(rest) = trimmed.strip_prefix("iso.") {
        // Read the integer N from the start of `rest`.
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            if let Ok(ndp) = digits.parse::<i32>() {
                // The fraction of a second is an int in C, which limits the
                // seconds to 9 decimal places.
                let ndp = ndp.min(9);
                let after = &rest[digits.len()..];
                let sep = match after.chars().next() {
                    Some('T') | Some('t') => 'T',
                    _ => ' ',
                };
                return (true, ndp, sep);
            }
        }
    }
    // Plain "iso" (or "iso." with no integer): date only.
    (true, -1, ' ')
}

// ---------------------------------------------------------------------------
// Frame trait implementation
// ---------------------------------------------------------------------------

impl Frame for TimeFrame {
    // The attribute strings of C's TimeFrame class.
    #[cfg(feature = "attribute-strings")]
    fn attr_set(&mut self, setting: &str) -> AstResult<()> {
        crate::attributes::timeframe::timeframe_set(self, setting)
    }
    #[cfg(feature = "attribute-strings")]
    fn attr_get(&self, name: &str) -> AstResult<String> {
        crate::attributes::timeframe::timeframe_get(self, name)
    }
    #[cfg(feature = "attribute-strings")]
    fn attr_test(&self, name: &str) -> AstResult<bool> {
        crate::attributes::timeframe::timeframe_test(self, name)
    }
    #[cfg(feature = "attribute-strings")]
    fn attr_clear(&mut self, name: &str) -> AstResult<()> {
        crate::attributes::timeframe::timeframe_clear(self, name)
    }
    #[cfg(feature = "attribute-strings")]
    fn attr_axis(&self, axis: usize) -> AstResult<super::axis::AxisHandle<'_>> {
        crate::attributes::frame::validate_axis(self, axis as i32, "astGetAxis")?;
        Ok(super::axis::AxisHandle(super::axis::AxisRef::Plain(
            &self.axis,
        )))
    }
    #[cfg(feature = "attribute-strings")]
    fn attr_axis_mut(&mut self, axis: usize) -> AstResult<super::axis::AxisHandleMut<'_>> {
        crate::attributes::frame::validate_axis(self, axis as i32, "astGetAxis")?;
        Ok(super::axis::AxisHandleMut(super::axis::AxisMut::Plain(
            &mut self.axis,
        )))
    }

    /// Always true: a TimeFrame always uses active units, and reports the
    /// flag as not set.
    // C: timeframe.c `GetActiveUnit`, `TestActiveUnit`.
    fn get_active_unit(&self) -> bool {
        true
    }
    /// Does nothing: a TimeFrame always uses active units; see
    /// [`get_active_unit`](TimeFrame::get_active_unit).
    fn set_active_unit(&mut self, _value: bool) {}
    fn test_active_unit(&self) -> bool {
        false
    }

    frame_attrs_title!();
    frame_attrs_domain!();
    frame_attrs_epoch!();
    frame_attrs_digits!();
    frame_attrs_observer!();
    frame_attrs_ident!();
    frame_attrs_match!();

    fn naxes(&self) -> usize {
        1
    }

    fn primary_frame(&self, axis: usize) -> (&dyn Frame, usize) {
        (self, axis)
    }

    /// The Label, set or default; see [`Frame::label`].
    ///
    /// The default is the System's [`label`](TimeSystem::label), such as
    /// `"Modified Julian Date"`, followed by `" offset from <date>"` when a
    /// non-zero TimeOrigin is set; with a date Format it is `"Date/Time"`,
    /// or `"Date"` for a Format with no time of day.
    /// A Unit set to a function of the default unit rewrites it, so
    /// `"log(d)"` gives `"log( Modified Julian Date )"`, and for Local Time
    /// the offset from UTC is appended, as in `" (UTC+2)"`.
    // C: timeframe.c `GetLabel` (2579).
    fn label(&self, axis: usize) -> AstResult<String> {
        Ok(match &self.ax(axis)?.label {
            Some(label) => label.clone(),
            None => self.default_axis_label()?,
        })
    }

    /// The Symbol, set or default; see [`Frame::symbol`].
    ///
    /// The default is `"MJD"`, `"JD"`, `"BEP"` or `"JEP"` for the System,
    /// rewritten for a Unit set to a function of the default unit, as the
    /// [`label`](TimeFrame::label) is.
    // C: timeframe.c `GetSymbol` (2741).
    fn symbol(&self, axis: usize) -> AstResult<String> {
        if let Some(symbol) = &self.ax(axis)?.symbol {
            return Ok(symbol.clone());
        }
        let symbol = match self.system {
            TimeSystem::Mjd => "MJD",
            TimeSystem::Jd => "JD",
            TimeSystem::Bepoch => "BEP",
            TimeSystem::Jepoch => "JEP",
        };
        super::frame_attrs::relabel_for_unit(
            symbol.to_string(),
            self.system.default_units(),
            self.axis.unit.as_deref(),
        )
    }

    /// The Unit, set or default; see [`Frame::unit`].
    ///
    /// The default is the System's default unit, as
    /// [`system`](TimeFrame::system) lists.
    /// A Unit that does not suit the System, such as `"km"`, can be set, but
    /// a conversion that needs it then fails with `ErrorCode::Badun`.
    // C: timeframe.c `GetUnit` (3253).
    fn unit(&self, axis: usize) -> AstResult<String> {
        Ok(match &self.ax(axis)?.unit {
            Some(unit) => unit.clone(),
            None => self.system.default_units().to_string(),
        })
    }

    /// Set the Unit; see [`unit`](TimeFrame::unit).
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1.
    /// - `ErrorCode::Attin` when the System is a Besselian epoch, which is
    ///   in years, and `unit` is not `"yr"`.
    // C: timeframe.c `SetUnit` (4958).
    fn set_unit(&mut self, axis: usize, unit: &str) -> AstResult<()> {
        self.ax(axis)?;
        if self.system == TimeSystem::Bepoch && unit != "yr" {
            return Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "astSetUnit(TimeFrame): Supplied Unit ({unit}) cannot be used because \
                     the TimeFrame represents Besselian Epoch which is defined in units \
                     of years (yr)."
                ),
            ));
        }
        // The Frame class's SetUnit follows (frame.c:10775).
        let unit = unit.trim_end();
        if self.get_active_unit() {
            let old = Frame::unit(self, axis)?;
            super::frame_attrs::new_unit(&mut self.axis, &old, unit)?;
        }
        self.axis.unit = Some(unit.to_string());
        Ok(())
    }

    axis_attrs_base_get!(format, digits, direction, top, bottom);
    axis_attrs_store!(label, symbol, format, digits, direction, top, bottom);
    fn test_unit(&self, axis: usize) -> AstResult<bool> {
        Ok(self.ax(axis)?.unit.is_some())
    }
    fn clear_unit(&mut self, axis: usize) -> AstResult<()> {
        // The Frame class's ClearUnit (frame.c:2527).
        if let Some(old) = self.ax_mut(axis)?.unit.take() {
            if self.get_active_unit() {
                let new = Frame::unit(self, axis)?;
                super::frame_attrs::new_unit(&mut self.axis, &old, &new)?;
            }
        }
        Ok(())
    }

    /// With a date Format, the gap is a round number of calendar units (a
    /// number of years, or 180, 120, 60, 30, 15, 10, 5, 4, 2 or 1 days, or
    /// a round number of hours, minutes or seconds), measured from the
    /// current time; otherwise it is chosen as for a plain axis.
    // C: timeframe.c `Gap` (timeframe.c:1838). Below half a second C hands
    // the parent `Gap` the gap divided by 86400 where seconds would be the
    // gap multiplied by it, and scales the result back up, so the gap stays
    // a power of ten times 1, 2 or 5 of a smaller unit; the port mirrors it.
    // A negative gap fails every comparison of the ladder and takes that
    // branch too.
    fn gap(&self, axis: usize, gap: f64) -> AstResult<(f64, Option<i32>)> {
        super::frame_attrs::validate_axis(axis, 1)?;
        let (df, ndp, _) = date_format(&self.format_str(1)?);
        if !df {
            return self.axis_gap(axis, gap);
        }
        let ts = self.timescale();
        let unit = Frame::unit(self, 1)?;
        let map = self.make_map(
            self.system(),
            TimeSystem::Mjd,
            ts,
            ts,
            self.time_origin(),
            0.0,
            &unit,
            "d",
        )?;
        let now = self.current_time()?;
        let xout = map.transform(&PointSet::from_rows([[now], [now + gap]]), true)?;
        let (x0, x1) = (xout.point(0)[0], xout.point(1)[0]);
        let mut mjdgap = x1 - x0;
        let mut ntick = None;
        let mut set = |g: f64, n: i32| {
            ntick = Some(n);
            g
        };
        mjdgap = if mjdgap >= 365.25 {
            let (g, n) = self.axis_gap(axis, mjdgap / 365.25)?;
            ntick = n.or(ntick);
            365.25 * g
        } else if mjdgap > 270.0 {
            set(365.25, 4)
        } else if mjdgap > 150.0 {
            set(180.0, 6)
        } else if mjdgap > 90.0 {
            set(120.0, 4)
        } else if mjdgap > 45.0 {
            set(60.0, 2)
        } else if mjdgap > 22.0 {
            set(30.0, 3)
        } else if mjdgap > 12.0 {
            set(15.0, 3)
        } else if mjdgap > 7.5 {
            set(10.0, 5)
        } else if mjdgap > 4.5 {
            set(5.0, 5)
        } else if mjdgap > 3.0 {
            set(4.0, 4)
        } else if mjdgap > 1.5 {
            set(2.0, 2)
        } else if mjdgap > 0.5 {
            set(1.0, 4)
        } else if ndp < 0 {
            // The Format has no time field.
            set(1.0, 2)
        } else if mjdgap >= 6.0 / 24.0 {
            set(12.0 / 24.0, 4)
        } else if mjdgap >= 3.0 / 24.0 {
            set(6.0 / 24.0, 3)
        } else if mjdgap >= 1.0 / 24.0 {
            set(2.0 / 24.0, 4)
        } else if mjdgap >= 30.0 / 1440.0 {
            set(60.0 / 1440.0, 4)
        } else if mjdgap >= 15.0 / 1440.0 {
            set(30.0 / 1440.0, 3)
        } else if mjdgap >= 5.0 / 1440.0 {
            set(10.0 / 1440.0, 5)
        } else if mjdgap >= 2.5 / 1440.0 {
            set(5.0 / 1440.0, 5)
        } else if mjdgap >= 1.0 / 1440.0 {
            set(2.0 / 1440.0, 4)
        } else if mjdgap >= 0.5 / 1440.0 {
            set(1.0 / 1440.0, 4)
        } else if mjdgap >= 15.0 / 86400.0 {
            set(30.0 / 86400.0, 3)
        } else if mjdgap >= 5.0 / 86400.0 {
            set(10.0 / 86400.0, 5)
        } else if mjdgap >= 2.5 / 86400.0 {
            set(5.0 / 86400.0, 5)
        } else if mjdgap >= 1.0 / 86400.0 {
            set(2.0 / 86400.0, 4)
        } else if mjdgap >= 0.5 / 86400.0 {
            set(1.0 / 86400.0, 4)
        } else {
            let (g, n) = self.axis_gap(axis, mjdgap / 86400.0)?;
            ntick = n.or(ntick);
            86400.0 * g
        };
        let xin = map.transform(&PointSet::from_rows([[x0], [x0 + mjdgap]]), false)?;
        Ok((xin.point(1)[0] - xin.point(0)[0], ntick))
    }

    /// With a date Format, the value is formatted a gap either side, and
    /// the two dates are compared field by field.
    /// When the first field that differs is the day or a time field, the
    /// result is the start of the coarser unit, taken from the earlier
    /// date, so that ticks a whole number of units apart fall on round
    /// values: midnight, or the first of the month.
    /// When it is the month or the year, whose lengths vary so that no gap
    /// divides them, the result is the start of that unit in the later
    /// date, the calendar boundary inside the window.
    // C: timeframe.c `Centre` (timeframe.c:625). The port differs from C
    // here, by decision: C sets the first differing field and every later
    // one to zero in the earlier date, so a day or month of zero is the
    // last day of the previous month or no date at all, and a year of
    // zero is no date (quirk "TimeFrame `Centre` zeroes a calendar field
    // that has no zero"). Fields are compared as C compares them, as runs
    // of digits read as integers.
    fn centre(&self, axis: usize, value: f64, gap: f64) -> AstResult<f64> {
        super::frame_attrs::validate_axis(axis, 1)?;
        if !date_format(&self.format_str(1)?).0 {
            return self.axis_centre(axis, value, gap);
        }
        let early = self.format(1, value - gap.abs())?;
        let late = self.format(1, value + gap.abs())?;
        let runs = |s: &str| -> Vec<(usize, usize)> {
            let b = s.as_bytes();
            let mut out = Vec::new();
            let mut i = 0;
            while i < b.len() {
                if b[i].is_ascii_digit() {
                    let start = i;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    out.push((start, i));
                } else {
                    i += 1;
                }
            }
            out
        };
        // The integer a run of digits gives, compared without its leading
        // zeros so that no run is too long to read.
        let int = |s: &str, (start, end): (usize, usize)| {
            s[start..end].trim_start_matches('0').to_owned()
        };
        let (runs1, runs2) = (runs(&early), runs(&late));
        let Some(first) = runs1
            .iter()
            .zip(&runs2)
            .position(|(&r1, &r2)| int(&early, r1) != int(&late, r2))
        else {
            return Ok(value);
        };
        // The year and month are the first two fields. Each field from
        // `from` on is set to its lowest value; the month and day, the
        // second and third fields, start at 1.
        let (base, base_runs, from) = if first >= 2 {
            (&early, &runs1, first)
        } else {
            (&late, &runs2, first + 1)
        };
        let mut fres = base.clone().into_bytes();
        for (ifld, &(start, end)) in base_runs.iter().enumerate().skip(from) {
            fres[start..end].fill(b'0');
            if ifld == 1 || ifld == 2 {
                fres[end - 1] = b'1';
            }
        }
        let fres = String::from_utf8(fres).expect("digits replaced by digits");
        // Text that cannot be read in full is no date; C then uses the Frame
        // centre.
        let (result, nread) = self.unformat(1, &fres)?;
        if nread != fres.len() {
            return self.axis_centre(axis, value, gap);
        }
        Ok(result)
    }

    /// With a date Format, every `-` is a separator between the fields of
    /// the date, not a minus sign.
    fn minus_signs(&self, axis: usize, fmt: &str, text: &str) -> AstResult<Vec<usize>> {
        super::frame_attrs::validate_axis(axis, 1)?;
        if date_format(fmt).0 {
            return Ok(Vec::new());
        }
        self.axis_minus_signs(axis, fmt, text)
    }

    /// With a date Format, `str2` is abbreviated by skipping the leading
    /// numeric fields it shares with `str1`, or with no `str1` to its last
    /// numeric field.
    // C: timeframe.c `Abbrev` (timeframe.c:439). A date field is a run of
    // digits and dots, so seconds and their fraction are one field.
    fn abbrev(&self, axis: usize, fmt: &str, str1: Option<&str>, str2: &str) -> AstResult<usize> {
        super::frame_attrs::validate_axis(axis, 1)?;
        if !date_format(fmt).0 {
            return self.axis_abbrev(axis, fmt, str1, str2);
        }
        let is_field = |c: &u8| c.is_ascii_digit() || *c == b'.';
        let skip_space = |b: &[u8]| {
            b.iter()
                .take_while(|&&c| super::axis_format::is_c_space(c))
                .count()
        };
        let b2 = str2.as_bytes();
        let Some(str1) = str1 else {
            // The start of the last field: step over each field and the
            // delimiters after it.
            let mut p2 = skip_space(b2);
            let mut result = 0;
            while p2 < b2.len() {
                result = p2;
                p2 += b2[p2..].iter().take_while(|c| is_field(c)).count();
                p2 += b2[p2..].iter().take_while(|c| !is_field(c)).count();
            }
            return Ok(result);
        };
        let b1 = str1.as_bytes();
        let (mut p1, mut p2) = (skip_space(b1), skip_space(b2));
        let mut result = p2;
        while p1 < b1.len() && p2 < b2.len() {
            let nc1 = b1[p1..].iter().take_while(|c| is_field(c)).count();
            let nc2 = b2[p2..].iter().take_while(|c| is_field(c)).count();
            if nc1 != nc2 || b1[p1..p1 + nc1] != b2[p2..p2 + nc1] {
                break;
            }
            p1 += nc1;
            p2 += nc2;
            p1 += b1[p1..].iter().take_while(|c| !is_field(c)).count();
            p2 += b2[p2..].iter().take_while(|c| !is_field(c)).count();
            result = p2;
        }
        Ok(result)
    }

    /// With a date Format, no fields are returned, but the value is: C
    /// checks that the text is a date and time of the form
    /// `yyyy-mm-dd[ hh:mm:ss[.s]]` and reads it, but never counts the
    /// fields it finds.
    // C: timeframe.c `Fields` (timeframe.c:1306), whose result stays 0 on the
    // date path; mirrored because Plot acts on the count
    // (c-library-quirks.md).
    fn fields(&self, axis: usize, fmt: &str, text: &str, maxfld: usize) -> AstResult<FieldSplit> {
        super::frame_attrs::validate_axis(axis, 1)?;
        if !date_format(fmt).0 {
            return self.axis_fields(axis, fmt, text, maxfld);
        }
        let space = super::axis_format::is_c_space;
        let mut bad = false;
        let mut state = 0;
        let mut ifld = 0;
        for &c in text.as_bytes() {
            if ifld >= maxfld || bad {
                break;
            }
            let digit = c.is_ascii_digit();
            // Each even state wants the first digit of a field; each odd
            // one reads digits until the separator that leads to the next.
            let (sep_ok, next) = match state {
                1 | 3 => (c == b'-', state + 1),
                5 => (c == b' ' || c == b'T', 6),
                7 | 9 => (c == b':', state + 1),
                11 => (c == b'.', 12),
                _ => (false, state),
            };
            match state {
                0 if digit => state = 1,
                0 if space(c) => {}
                2 | 4 | 6 | 8 | 10 | 12 if digit => state += 1,
                13 if digit || space(c) => {}
                1 | 3 | 5 | 7 | 9 | 11 if digit => {}
                1 | 3 | 5 | 7 | 9 | 11 if sep_ok => {
                    state = next;
                    ifld += 1;
                }
                _ => bad = true,
            }
        }
        Ok(FieldSplit {
            fields: Vec::new(),
            value: if bad {
                BAD_VALUE
            } else {
                self.unformat(axis, text)?.0
            },
        })
    }

    fn format(&self, axis: usize, value: f64) -> AstResult<String> {
        if axis != 1 {
            return Err(AstError::new(
                ErrorCode::Axiin,
                format!("TimeFrame has 1 axis, got axis={axis}"),
            ));
        }
        if crate::mappings::helpers::is_bad_or_nonfinite(value) {
            return Ok("<bad>".to_string());
        }

        // If the Format string does not request a date, use the default
        // numeric format. The parent (non-date) Format default is `%1.7G`:
        // 7 *significant* digits (frame.c GetDefaultFormat, default Digits=7).
        let (is_date, ndp, sep) = date_format(self.set_format());
        if !is_date {
            let digits = self.axis_digits(1)?;
            return crate::frames::axis_format::format_value(&self.format_str(1)?, digits, value);
        }

        // Date branch (timeframe.c:1694-1736). Convert the value to an
        // absolute MJD in days, then split into calendar fields.
        let mut mjd = self.value_to_mjd(value)?;

        // If no time fields will be produced, round to the nearest day.
        if ndp < 0 {
            mjd = mjd.round();
        }

        // A time outside the calendar has no date, and is formatted as a bad
        // value is.
        let Some((iy, im, id, fd)) = mjd
            .is_finite()
            .then(|| crate::pal::djcl(mjd).ok())
            .flatten()
        else {
            return Ok("<bad>".to_string());
        };
        // "%4d-%2.2d-%2.2d" — the year is space-padded to width 4.
        let mut out = format!("{iy:4}-{im:02}-{id:02}");

        if ndp >= 0 {
            let (_sign, ihmsf) = crate::pal::dd2tf(ndp, fd);
            let (h, m, s, frac) = (ihmsf[0], ihmsf[1], ihmsf[2], ihmsf[3]);
            if ndp > 0 {
                let width = ndp as usize;
                out.push_str(&format!("{sep}{h:02}:{m:02}:{s:02}.{frac:0width$}"));
            } else {
                out.push_str(&format!("{sep}{h:02}:{m:02}:{s:02}"));
            }
        }

        Ok(out)
    }

    fn unformat(&self, axis: usize, text: &str) -> AstResult<(f64, usize)> {
        if axis != 1 {
            return Err(AstError::new(
                ErrorCode::Axiin,
                format!("TimeFrame has 1 axis, got axis={axis}"),
            ));
        }

        // First attempt a plain numeric read (C calls the parent Frame
        // unformat with any date Format temporarily cleared). We replicate
        // the parent's float scan directly.
        let (val1, nc1) = numeric_unformat(text);

        // Now attempt to read an ISO date/time. astReadDateTime requires the
        // whole string to parse, but astUnformat allows trailing text, so we
        // find the longest leading substring that yields a non-bad value by
        // truncating from the full (trailing-whitespace-trimmed) length down.
        let l = text.trim_end().len();
        let mut mjd = BAD_VALUE;
        let mut lt = 0usize;
        for cut in (1..=l).rev() {
            // Only cut on a char boundary.
            if !text.is_char_boundary(cut) {
                continue;
            }
            if let Some(m) = crate::frames::date_time::read_date_time(&text[..cut]) {
                mjd = m;
                lt = cut;
                break;
            }
        }
        // If the whole non-blank start parsed, include any trailing
        // whitespace in the consumed-character count.
        if lt >= l {
            lt = text.len();
        }

        // If no date/time could be read, or the numeric read was at least as
        // long, return the numeric value (assumed already in the frame's
        // system and units).
        if is_bad(mjd) || nc1 >= l {
            return Ok((val1, nc1));
        }

        // A date/time was read and is the better match. Determine the input
        // timescale: a Besselian-epoch string ("B...") is TT, otherwise the
        // frame's own TimeScale.
        let first = text.trim_start().chars().next();
        let ts1 = if matches!(first, Some('B') | Some('b')) {
            TimeScale::Tt
        } else {
            self.timescale
        };
        let value = self.mjd_to_value(mjd, ts1)?;
        Ok((value, lt))
    }

    fn distance(&self, a: &[f64], b: &[f64]) -> AstResult<f64> {
        super::assert_points_len("distance", self.naxes(), &[a, b]);
        Ok(super::cartesian_distance(&a[..1], &b[..1]))
    }

    fn angle(&self, a: &[f64], b: &[f64], c: &[f64]) -> AstResult<f64> {
        super::assert_points_len("angle", self.naxes(), &[a, b, c]);
        let va = a[0];
        let vb = b[0];
        let vc = c[0];
        if is_c_bad(va) || is_c_bad(vb) || is_c_bad(vc) {
            return Ok(BAD_VALUE);
        }
        let ab = va - vb;
        let cb = vc - vb;
        if ab * cb >= 0.0 {
            Ok(0.0)
        } else {
            Ok(std::f64::consts::PI)
        }
    }

    fn offset(&self, from: &[f64], to: &[f64], dist: f64) -> AstResult<Vec<f64>> {
        super::assert_points_len("offset", self.naxes(), &[from, to]);
        Ok(super::cartesian_offset(&from[..1], &to[..1], dist))
    }

    fn norm(&self, coords: &mut [f64]) -> AstResult<()> {
        super::assert_points_len("norm", self.naxes(), &[&*coords]);
        // Time coordinates are unbounded — no normalization needed.
        Ok(())
    }

    fn snapshot(&self) -> DynFrame {
        Box::new(self.clone())
    }

    fn map_from(&self, previous: &dyn Frame) -> AstResult<DynMapping> {
        super::find_frame::integrity_mapping(previous, self)
    }

    fn equal(&self, other: &dyn Frame) -> bool {
        // C Frame equality is conversion-based (frame.c:3549); TimeFrame
        // does not override it. A difference in System/TimeScale/Epoch/
        // TimeOrigin yields a non-UnitMap time conversion and so the
        // frames compare unequal.
        super::find_frame::frames_equal(self, other)
    }

    fn system_string(&self) -> AstResult<Option<&str>> {
        Ok(Some(self.system.as_str()))
    }

    // -----------------------------------------------------------------
    // Match-control attributes (mirror C `astGet/SetMinAxes` etc.).
    // -----------------------------------------------------------------

    // -----------------------------------------------------------------
    // Match / SubFrame / Overlay (timeframe.c).
    // -----------------------------------------------------------------

    fn overlay(&self, template_axes: &[i32], result: &mut dyn Frame) -> AstResult<()> {
        timeframe_overlay(self, template_axes, result)
    }

    fn axis_overlay_source(&self, axis: usize) -> Option<super::overlay::AxisOverlaySource> {
        (axis == 1).then(|| {
            super::overlay::AxisOverlaySource(super::axis::FrameAxis::Plain(self.axis.clone()))
        })
    }

    fn apply_axis_overlay(&mut self, axis: usize, source: &super::overlay::AxisOverlaySource) {
        if axis == 1 {
            let mut target = super::axis::FrameAxis::Plain(self.axis.clone());
            source.apply_to(&mut target);
            if let super::axis::FrameAxis::Plain(a) = target {
                self.axis = a;
            }
        }
    }

    fn overlay_system_from(&mut self, template: &dyn std::any::Any) -> AstResult<()> {
        if let Some(t) = template.downcast_ref::<TimeFrame>() {
            if t.test_system() {
                self.set_system(t.system)?;
            }
            if t.test_align_system() {
                self.set_align_system(t.align_system());
            }
        }
        Ok(())
    }

    // object.c `Cast`: a copy into its own class, and into the class it is
    // derived from, a plain Frame, a copy of the Frame it is.
    fn cast(&self, other: &dyn Frame) -> AstResult<Option<DynFrame>> {
        if other.as_any().is::<TimeFrame>() {
            return Ok(Some(self.snapshot()));
        }
        if other
            .as_any()
            .downcast_ref::<crate::frames::BasicFrame>()
            .is_some()
        {
            Ok(Some(Box::new(crate::frames::cast_to_basic_frame(
                self,
                &self.attrs,
            )?)))
        } else {
            Ok(None)
        }
    }

    fn match_template(
        &self,
        target: &dyn Frame,
        match_sub: bool,
    ) -> AstResult<Option<super::find_frame::MatchResult>> {
        // Step 1: parent (Frame class) Match for cardinality + Domain.
        let parent = super::find_frame::default_match(self, target, match_sub)?;
        if parent.is_none() {
            return Ok(None);
        }

        // Step 2: walk astPrimaryFrame on each target axis looking
        // for a TimeFrame.
        let target_naxes = target.naxes();
        let mut target_axis0: Option<usize> = None;
        for iaxis in 0..target_naxes {
            let (primary, _) = crate::frames::specframe::primary_frame_walk(target, iaxis);
            if primary.as_any().downcast_ref::<TimeFrame>().is_some() {
                target_axis0 = Some(iaxis);
                break;
            }
        }
        let Some(target_axis0) = target_axis0 else {
            return Ok(None);
        };

        // Step 3: 1-axis associations.
        let template_axes_vec = vec![0i32];
        let target_axes_vec = vec![target_axis0 as i32];

        // Step 4: defer to target's SubFrame.
        let Some((map, result)) =
            target.sub_frame(Some(self), 1, &target_axes_vec, &template_axes_vec)?
        else {
            return Ok(None);
        };

        Ok(Some(super::find_frame::MatchResult {
            template_axes: template_axes_vec,
            target_axes: target_axes_vec,
            map,
            result,
        }))
    }

    fn sub_frame(
        &self,
        template: Option<&dyn Frame>,
        result_naxes: usize,
        target_axes: &[i32],
        template_axes: &[i32],
    ) -> AstResult<Option<(DynMapping, DynFrame)>> {
        timeframe_sub_frame(self, template, result_naxes, target_axes, template_axes)
    }

    fn pick_axes_snapshot(&self, target_axes: &[i32]) -> AstResult<DynFrame> {
        if target_axes.len() == 1 && target_axes[0] == 0 {
            return Ok(Box::new(self.clone()));
        }
        // Otherwise a plain Frame holding a copy of the Axis object on each
        // axis selected from this one (frame.c:11017 `astSetAxis`).
        let mut bf = super::basic::BasicFrameBuilder::new(target_axes.len()).build()?;
        for (i, &t) in target_axes.iter().enumerate() {
            if t == 0 {
                bf.set_axis_object(i + 1, super::axis::FrameAxis::Plain(self.axis.clone()));
            }
        }
        Ok(Box::new(bf))
    }
}

// ---------------------------------------------------------------------------
// Match / SubFrame / Overlay helpers
// ---------------------------------------------------------------------------

/// C's TimeFrame `Overlay` (timeframe.c:4440), a method of the template.
///
/// When `result` is a TimeFrame whose System the template sets to a new
/// value, its Title, Label and Symbol are cleared. The Frame-class part
/// follows, which sets the System on a TimeFrame result only, and then the
/// TimeFrame attributes in C's order: TimeOrigin before TimeScale, so
/// setting TimeScale re-expresses the template's origin as if it were in
/// the result's old timescale.
fn timeframe_overlay(
    template_time: &TimeFrame,
    template_axes: &[i32],
    result: &mut dyn Frame,
) -> AstResult<()> {
    if let Some(result_time) = result.as_any_mut().downcast_mut::<TimeFrame>() {
        if template_time.system != result_time.system && template_time.test_system() {
            result_time.clear_title();
            result_time.axis.label = None;
            result_time.axis.symbol = None;
        }
    }

    super::overlay::frame_overlay(template_time, template_axes, result)?;

    if let Some(result_time) = result.as_any_mut().downcast_mut::<TimeFrame>() {
        if let Some(ts) = template_time.align_timescale {
            result_time.set_align_timescale(ts);
        }
        if let Some(v) = template_time.lt_offset {
            result_time.set_lt_offset(v);
        }
        if let Some(v) = template_time.time_origin {
            result_time.set_time_origin(v);
        }
        if template_time.test_timescale() {
            result_time.set_timescale(template_time.timescale)?;
        }
    }
    Ok(())
}

/// Mirrors C `SubFrame` for TimeFrame.
fn timeframe_sub_frame(
    target: &TimeFrame,
    template: Option<&dyn Frame>,
    result_naxes: usize,
    target_axes: &[i32],
    template_axes: &[i32],
) -> AstResult<Option<(DynMapping, DynFrame)>> {
    // Result-is-a-TimeFrame branch.
    if result_naxes == 1 && target_axes.len() == 1 && target_axes[0] == 0 {
        // Result is a copy of the target, with template attributes
        // overlaid.
        let mut result = target.clone();

        // The alignment Frame, whose AlignTimeScale is used, is the
        // template when it is a TimeFrame, and otherwise the target
        // (timeframe.c:5266-5281).
        let mut align_frm = target;
        // With no template the target's own TimeScale is used, which must
        // be set where UseDefs is false (timeframe.c:5366).
        if template.is_none() {
            target.verify_attrs("convert between different time systems", "TimeScale")?;
        }
        if let Some(t) = template {
            t.overlay(template_axes, &mut result)?;
            if let Some(t) = t.as_any().downcast_ref::<TimeFrame>() {
                align_frm = t;
            }
        }
        let map: DynMapping = target.make_time_mapping(&result, align_frm)?;
        return Ok(Some((map, Box::new(result))));
    }

    // Result is not a TimeFrame (timeframe.c:5325): set explicitly the
    // attributes whose defaults come from this class, and clear the
    // System, which only this class understands, on a copy, then select the
    // axes as the Frame class does.
    let mut temp = target.clone();
    super::find_frame::set_class_defaults(&mut temp)?;
    temp.clear_system()?;
    temp.clear_align_system();
    super::find_frame::default_sub_frame(&temp, template, target_axes, template_axes)
}

// ---------------------------------------------------------------------------
// Serialization
// ---------------------------------------------------------------------------

impl Serializable for TimeFrame {
    fn class_name(&self) -> &'static str {
        "TimeFrame"
    }

    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Description of time coordinate system".to_string());

        // The Object class's part: Ident, when set (object.c Dump).
        super::frame_attrs::write_object_part(
            &mut node,
            &self.attrs.id,
            self.attrs.ident.as_deref(),
            self.attrs.use_defs,
            crate::frames::Frame::use_defs(self),
            &self.attrs.assoc,
        )?;

        // The Frame class's part, read through this class's getters
        // (frame.c:14250), then the Axis (frame.c:14777).
        super::frame_attrs::write_frame_cards(
            &mut node,
            &super::frame_attrs::TraitDump {
                frame: self,
                attrs: &self.attrs,
                system: (self.system_set, self.system.as_str().to_string()),
                align_system: (
                    self.align_system.is_some(),
                    self.align_system().as_str().to_string(),
                ),
                perm: vec![0],
                is_frame: false,
                own_naxes: 1,
                mapping: None,
            },
        )?;
        let axis_node = self.axis.to_dump_node();
        node.push_full_capped_object("Ax1", axis_node, Some("Axis number 1".to_string()));

        // IsA Frame marker.
        node.push_isa("Frame", Some("Coordinate system description".to_string()));

        // --- TimeFrame-specific attributes (after IsA Frame) ---

        // TmScl (TimeScale): active when explicitly set, otherwise
        // written commented with the default value. Mirrors
        // `timeframe.c::Dump` lines 6799-6800 (`set = TestTimeScale`;
        // value = GetTimeScale, which is TT for BEPOCH else TAI — the
        // value `self.timescale` already holds when unset).
        if self.timescale_set {
            node.push_string(
                "TmScl",
                self.timescale.as_str(),
                Some("Time scale".to_string()),
            );
        } else {
            node.push_unset(
                "TmScl",
                NodeValue::String(self.timescale.as_str().to_string()),
                Some("Time scale".to_string()),
            );
        }

        // ATmScl, TmOrg and LTOff: active when set, otherwise the defaults
        // their getters give (timeframe.c `Dump`).
        node.write_string(
            "ATmScl",
            self.align_timescale.is_some(),
            false,
            self.align_timescale().as_str(),
            "Alignment time scale",
        );
        node.write_double(
            "TmOrg",
            self.time_origin
                .is_some_and(|v| !crate::mappings::helpers::is_bad_or_nonfinite(v)),
            false,
            self.time_origin(),
            "Time offset",
        );
        node.write_double(
            "LTOff",
            self.lt_offset.is_some(),
            false,
            self.lt_offset(),
            "Local Time offset from UTC",
        );

        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let frame = &whole.section("Frame");
        // astLoadFrame's checks of the axes, then the class's own that it
        // has one (frame.c `astCheckLoadedNaxes`).
        let (naxes, _) = super::frame_attrs::load_frame_axes(frame, &whole.class)?;
        super::frame_attrs::check_loaded_naxes(&whole.class, naxes, 1)?;
        let node = &whole.section("TimeFrame");
        // Read System. The unset default is MJD (timeframe.c:2911), so an
        // absent `System=` line decodes to an MJD frame with system_set
        // false.
        let read =
            super::frame_attrs::read_system_item(frame, "System", "System", TimeSystem::parse)?;
        let system = read.unwrap_or(TimeSystem::Mjd);
        let system_present = read.is_some();

        let mut tf = TimeFrame::new(system);
        // TimeFrame::new flags System as set; honor the serialized
        // set-ness instead (a commented `System=` line means unset).
        tf.system_set = system_present;

        // The Frame-class attributes (frame.c `astLoadFrame`), then the
        // ClLat and ClLon items older versions of AST wrote in place of
        // ObsLat and ObsLon, read only when those are absent (timeframe.c:7248).
        tf.attrs = super::frame_attrs::read_frame_attrs(whole);
        if tf.attrs.obs_lat.is_none() && node.get("ClLat").is_some() {
            tf.attrs.obs_lat = Some(node.get_double("ClLat", 0.0));
        }
        if tf.attrs.obs_lon.is_none() && node.get("ClLon").is_some() {
            tf.attrs.obs_lon = Some(node.get_double("ClLon", 0.0));
        }

        // TmScl and ATmScl are stored as read, as C's loader does, so a
        // BEPOCH TimeScale is not checked; a name C does not know is
        // AST__ATTIN (timeframe.c:7205).
        let read_scale = |key: &str| {
            super::frame_attrs::read_system_item(node, key, "time scale", TimeScale::parse)
        };
        if let Some(ts) = read_scale("TmScl")? {
            tf.timescale = ts;
            tf.timescale_set = true;
        }
        if let Some(ts) = read_scale("ATmScl")? {
            tf.align_timescale = Some(ts);
        }

        // TmOrg (TimeOrigin).
        if node.get("TmOrg").is_some() {
            tf.time_origin = Some(node.get_double("TmOrg", 0.0));
        }

        // LTOff (LTOffset).
        if node.get("LTOff").is_some() {
            tf.lt_offset = Some(node.get_double("LTOff", 0.0));
        }

        if let Some(system) =
            super::frame_attrs::read_system_item(frame, "AlSys", "AlignSystem", TimeSystem::parse)?
        {
            tf.align_system = Some(system);
        }

        // The Axis attributes live in the Ax1 Axis child node.
        if let Some(axis_node) = frame.get_object("Ax1") {
            tf.axis = super::axis::Axis::read(axis_node);
        }
        if let Some(f) = tf.axis.apply_frame_axis_keys(frame, 1) {
            tf.axis.format = Some(f);
        }

        Ok(tf)
    }
}

impl crate::keymap::assoc::HasAssocKeyMap for TimeFrame {
    fn assoc_keymap_mut(&mut self) -> &mut crate::keymap::assoc::AssocKeyMap {
        &mut self.attrs.assoc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_set_tracking_independent_of_value() {
        // A frame built with an explicit System (even the default MJD)
        // reports System set, mirroring C `astTimeFrame("System=MJD")`.
        let f = TimeFrame::new(TimeSystem::Mjd);
        assert!(f.test_system());
        assert_eq!(f.system(), TimeSystem::Mjd);
        // Clearing reverts to the unset MJD default.
        let mut f = TimeFrame::new(TimeSystem::Jd);
        f.clear_system().unwrap();
        assert!(!f.test_system());
        assert_eq!(f.system(), TimeSystem::Mjd);
    }

    #[test]
    fn match_template_timeframe_self() {
        let template = TimeFrame::new(TimeSystem::Jd);
        let target = TimeFrame::new(TimeSystem::Jd);
        let m = template
            .match_template(&target, false)
            .unwrap()
            .expect("self-match");
        assert_eq!(m.template_axes, vec![0]);
        assert_eq!(m.target_axes, vec![0]);
    }

    #[test]
    fn match_template_timeframe_against_basicframe_fails() {
        let template = TimeFrame::new(TimeSystem::Jd);
        let target = crate::frames::BasicFrameBuilder::new(1).build().unwrap();
        let result = template.match_template(&target, false).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn sub_frame_timeframe_to_timeframe_identity() {
        let target = TimeFrame::new(TimeSystem::Jd);
        let template = TimeFrame::new(TimeSystem::Jd);
        let (map, result) = target
            .sub_frame(Some(&template), 1, &[0], &[0])
            .unwrap()
            .expect("identity sub_frame");
        assert_eq!(map.nin(), 1);
        assert_eq!(map.nout(), 1);
        let r = result.as_any().downcast_ref::<TimeFrame>().unwrap();
        assert_eq!(r.system(), TimeSystem::Jd);
    }

    #[test]
    fn overlay_template_copies_set_system() {
        let mut template = TimeFrame::new(TimeSystem::Mjd);
        template.set_system(TimeSystem::Jepoch).unwrap();
        assert!(template.test_system());
        let target = TimeFrame::new(TimeSystem::Mjd);
        let mut result: DynFrame = Box::new(target);
        template.overlay(&[0], result.as_mut()).unwrap();
        let r = result.as_any().downcast_ref::<TimeFrame>().unwrap();
        assert_eq!(r.system(), TimeSystem::Jepoch);
    }

    #[test]
    fn overlay_template_skips_unset_system() {
        let mut template = TimeFrame::new(TimeSystem::Mjd);
        template.clear_system().unwrap();
        assert!(!template.test_system());
        let target = TimeFrame::new(TimeSystem::Jd);
        let mut result: DynFrame = Box::new(target);
        template.overlay(&[0], result.as_mut()).unwrap();
        let r = result.as_any().downcast_ref::<TimeFrame>().unwrap();
        assert_eq!(r.system(), TimeSystem::Jd);
    }

    #[test]
    fn pick_axes_snapshot_full_returns_timeframe() {
        let target = TimeFrame::new(TimeSystem::Jd);
        let snap = target.pick_axes_snapshot(&[0]).unwrap();
        let r = snap.as_any().downcast_ref::<TimeFrame>().unwrap();
        assert_eq!(r.system(), TimeSystem::Jd);
    }
}

#[cfg(test)]
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../tests/frame_api_oracle/cases.rs"]
mod frame_api_cases;

/// `current_time` reads the clock, so the conversion behind it is checked
/// at the clock reading C's `astCurrentTime` used.
#[cfg(test)]
mod current_time_tests {
    use super::*;

    #[test]
    fn time_at_unix_seconds_follows_astcurrenttime() {
        let mut jepoch = TimeFrame::unset_system();
        jepoch.set_system(TimeSystem::Jepoch).unwrap();
        jepoch.set_timescale(TimeScale::Tdb).unwrap();
        let mut hours = TimeFrame::unset_system();
        hours.set_system(TimeSystem::Mjd).unwrap();
        hours.set_timescale(TimeScale::Utc).unwrap();
        hours.set_time_origin(60000.0);
        Frame::set_unit(&mut hours, 1, "h").unwrap();
        let mut bepoch = TimeFrame::unset_system();
        bepoch.set_system(TimeSystem::Bepoch).unwrap();
        bepoch.set_timescale(TimeScale::Tt).unwrap();
        let frames = [TimeFrame::unset_system(), jepoch, hours, bepoch];
        for (tf, &(attrs, want)) in frames.iter().zip(frame_api_cases::TIMES) {
            let got = tf.time_at_unix_seconds(frame_api_cases::SYSTIME).unwrap();
            assert_eq!(got, want, "{attrs}");
        }
        // The live reading lands on the same axis.
        assert!(TimeFrame::unset_system().current_time().unwrap() > 60000.0);
    }
}

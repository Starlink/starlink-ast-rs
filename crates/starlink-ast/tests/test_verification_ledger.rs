// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! One place that knows every way a gate in this crate can be relaxed.
//!
//! Relaxations accumulate quietly: a named exclusion list here, a manifest
//! column there, a comparator that strips a line somewhere else. Each is
//! defensible on its own and the total is what matters, so this test counts
//! them and holds the total to a table. Changing a number is then a deliberate
//! act with a diff, not a discovery someone makes months later.
//!
//! Two assertions:
//!
//! 1. **Every relaxation is the size the table says.** Widening one fails here
//!    even if the gate it relaxes still passes.
//! 2. **No unlisted relaxation exists.** A new `const NAME_EXCLUDED` /
//!    `_LICENSED` / `_SKIPPED` in any test fails until it is added to the
//!    table, which is the point where its reason has to be written down.
//!
//! The table is mirrored in `PLAN.md` §6 for readers; this is the copy that is
//! executable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn fixtures() -> PathBuf {
    tests_dir().join("fixtures")
}

/// Every named relaxation, its size, and why it exists.
///
/// Fields: source file, const name, expected entry count, reason.
const LEDGER: &[(&str, &str, usize, &str)] = &[
    (
        "test_frameset_integrity.rs",
        "SPHMAP_DRIFT_LICENSED",
        1,
        "sky_alignoffset_galactic: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, compared within 3 ULP, the most measured \
         (MEASURED_BOUND), each case failing if it matches C exactly",
    ),
    (
        "test_skyframe.rs",
        "SKY_OFFSET_SPHMAP_DRIFT_LICENSED",
        4,
        "the origin, origin_refp, permuted_origin and pole offset maps: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, compared within 16 ULP, the most measured \
         (MEASURED_BOUND), each case failing if it matches C exactly",
    ),
    (
        "test_tran_grid_oracle.rs",
        "SPHMAP_DRIFT_LICENSED",
        3,
        "the tan_small_exact, tan_small_divided and tan_big grids, the last carrying an endpoint's difference along each row: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, compared within 4 ULP, the most measured \
         (MEASURED_BOUND), each case failing if it matches C exactly",
    ),
    (
        "test_tran_grid_oracle.rs",
        "SPHMAP_DRIFT_LICENSED_QUADS",
        1,
        "the quadratic fit of tan, 9 of whose 140 fitted values are 1 ULP from C's: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, compared within 1 ULP or 6e-23 absolute, the most measured \
         (MEASURED_QUAD_BOUND), the case failing if it matches C exactly",
    ),
    (
        "test_fitschan_encodings_oracle.rs",
        "SPHMAP_DRIFT_LICENSED",
        2,
        "the FITS-WCS writes of tan_offset_origin and tan_offset_pole, whose PC matrix comes through it: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, compared within 1 ULP or 2e-17 absolute, the most measured \
         (MEASURED_BOUND), each case failing if it matches C exactly",
    ),
    (
        "test_fitschan_fiducial_oracle.rs",
        "SPHMAP_DRIFT_LICENSED",
        99,
        "headers read and written with a fiducial point away from the reference point, 99 of 119: \
         values computed through SphMap, whose vectorized sines, cosines and arctangents are each \
         within 1 ULP of C's, compared within 2 ULP or 3e-13 absolute, the most measured \
         (MEASURED_BOUND), each case failing if it matches C exactly; the native dumps are compared \
         exactly",
    ),
    (
        "test_fitschan_cursor_oracle.rs",
        "SPHMAP_DRIFT_LICENSED",
        2,
        "the sky_offset_system_rw and alt_axes_alt_offset transcripts: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, compared within 7e-16 absolute, the most measured \
         (MEASURED_BOUND), each case failing if it matches C exactly",
    ),
    (
        "test_lsst_oracle.rs",
        "SPHMAP_DRIFT_LICENSED",
        4,
        "the LSST FrameSet's forward transforms (one value 1 ULP from C) and inverse transforms \
         (up to 4.5e-10 pixel), as read and simplified: values computed through SphMap, whose vectorized \
         sines, cosines and arctangents are each within 1 ULP of C's, the inverse's difference carried \
         by PolyMap's iterative inverse, which stops at the Mapping's TolInv of 1e-7 pixel; each \
         comparison failing if it matches C exactly",
    ),
    (
        "test_plot3d.rs",
        "SPHMAP_DRIFT_LICENSED",
        2,
        "the cube and cube_perm construction cases, whose points go through the FITS header's sky \
         projection: values computed through SphMap, whose vectorized sines, cosines and arctangents \
         are each within 1 ULP of C's, compared within 1 ULP or 2e-14 absolute, the most measured, the \
         floor for graphics coordinates whose sky rounding the pixel scale magnifies; a case failing if \
         it matches C exactly",
    ),
    (
        "test_plot3d.rs",
        "SPHMAP_DRIFT_LICENSED_CHANGES",
        10,
        "the changes of the cube whose points drift as the construction cases' do (set_current:3, \
         clear_current, add_galactic, add_frameset, remap_zoom:2, remap_zoom:2;remap_zoom:2, \
         remove_frame:1, add_perm, add_perm;set_current:3;find_frame:PERM and set_unit:3:GHz), compared within the \
         same bound; the cube's other changes match C exactly and are compared exactly; a licensed \
         change failing if it matches C exactly",
    ),
    (
        "test_transform_oracle.rs",
        "UNTRANSFORMABLE",
        7,
        "fixtures that load as a bare Frame, which has no transform in the \
         port (six serialisation dumps and the 3-D Frame of plot3d/inputs); \
         each records whether C's outputs equal its inputs per direction, \
         and the gates check that against the oracle",
    ),
    (
        "test_fitschan_cursor_oracle.rs",
        "EXCLUDED",
        4,
        "three NATIVE reads the port parses whole where C reads card by card, \
         and native_full_1, whose RefCnt and Nobj comment cards the port has \
         no counterpart for (the rest is compared)",
    ),
    (
        "test_object_id_oracle.rs",
        "EXCLUDED",
        6,
        "C copies or shares an Object where the port moves or clones it, so \
         object IDs differ (feedback-no-clone-copy-emulation)",
    ),
    (
        "test_channel_read_oracle.rs",
        "EXCLUDED",
        1,
        "string_for_int: C stops reading part way through an Object whose \
         number it cannot read, so its next read starts there; the port reads \
         the whole Object first",
    ),
    (
        "test_fixture_read_warnings_oracle.rs",
        "EXCLUDED",
        0,
        "empty: every native fixture reads and dumps as C does",
    ),
    (
        "test_fixture_full_dump_oracle.rs",
        "EXCLUDED",
        0,
        "empty: every native fixture reads and dumps as C does",
    ),
    (
        "test_plot3d.rs",
        "NATIVE_DUMP_EXCLUDED",
        0,
        "empty: every plot3d_native_oracle Plot3D dumps as C does at Full -1, 0 and 1",
    ),
    (
        "test_plot3d.rs",
        "LOG_EXCLUDED",
        1,
        "refused, whose C log is the six ERR lines of the Plot methods C refuses on a Plot3D, \
         which do not exist on Plot3D; excluded_logs_still_differ fails when it matches",
    ),
    (
        "test_plot3d.rs",
        "SVG_EXCLUDED",
        0,
        "empty: every cases.txt row with a camera projects its recorded scene onto an SvgGrf \
         matching C's SVG element for element (positions within one pixel, angles and font \
         sizes within one unit); svg_exclusions_still_differ fails when a listed row matches",
    ),
    (
        "test_plot3d.rs",
        "CONSTRUCTION_LOG_DIVERGENCES",
        1,
        "planes: the 32 G3DAttr lines C logs before any action, because its construction runs \
         its invisible grids through the linked backend and the port's has none; only those \
         lines are dropped, each asserted a G3DAttr line, and the rest of the row is compared; \
         construction_divergences_still_hold pins the count and that every other row starts \
         with ACTION",
    ),
    (
        "test_plot3d.rs",
        "DRAW_DIVERGENCES",
        1,
        "border_2d_current: C reports the 2-D current Frame and goes on to draw the box's three \
         edges, because its backend call ignores the bad status, where the port draws nothing \
         after an error (c-library-quirks.md); the case's status and messages are still \
         compared and the port must log nothing; plot3d_draw_errors_match_the_c_library fails \
         when C's log for it is empty",
    ),
    (
        "test_plot3d.rs",
        "STRING_DUMP_EXCLUDED",
        1,
        "update_fails: the dump after the invisible grid that brings an inner Plot up to date \
         fails; C's grid returns before clearing the LogTicks and LogLabel it set, the port's \
         puts them back (c-library-quirks.md); the case's operations are still compared, and \
         plot3d_string_dump_exclusions_still_differ fails when the dumps match",
    ),
    (
        "test_fitschan_sipok_oracle.rs",
        "EXCLUDED",
        0,
        "empty: every SipOK encoding write matches C",
    ),
    (
        "test_fitschan_encodings_oracle.rs",
        "EXCLUDED",
        0,
        "empty: every encoding write matches C",
    ),
    (
        "test_simplify_regression.rs",
        "DEFERRED",
        0,
        "empty: every simplify manifest fixture loads",
    ),
    (
        "../../ast-oracle-tests/tests/call_count_parity.rs",
        "COUNT_PARITY_EXCLUDED",
        53,
        "tier 4, not run in CI: sections whose libm/PAL/ERFA call counts differ \
         from C's because C does work the port does not need (selector Regions \
         re-closed in place, CompressMatrix's per-row sqrt); never the port \
         skipping work",
    ),
    (
        "test_region_stc_oracle.rs",
        "ERROR_ELLIPSE_LICENSED",
        3,
        "off the macOS capture platform only: the sky AstroCoords Error \
         Ellipse, an ill-conditioned fit to an almost circular shape, whose \
         defining points move with last-bit libm differences; the rest of each \
         dump is still compared",
    ),
    (
        "test_fitschan_encodings_oracle.rs",
        "VALUES_LICENSED",
        0,
        "empty: tan_offset_origin and tan_offset_pole, its two entries, match C \
         since MatrixMap products are formed in C's order; kept so a newly \
         diagnosed last-digit difference in a write has a home",
    ),
    (
        "test_fitschan_tab_write_oracle.rs",
        "TAB_WRITE_EXCLUDED",
        0,
        "empty: sparse, the last case, matches C since FrameSet integrity \
         stopped remapping the current Frame with a UnitMap; kept so a newly \
         diagnosed -TAB write difference has a home",
    ),
    (
        "test_regions_c.rs",
        "REGIONS_C_GAP_EXCLUDED",
        1,
        "checkEllipse Errors 15-17: an Ellipse mapped through a full MatrixMap \
         and back. C keeps an unrotated Box uncertainty; the port carries the \
         rotation and fails mapping back. region_gaps_still_differ fails when \
         it closes",
    ),
    (
        "test_regionhardening.rs",
        "REGION_HARDENING_EXCLUDED",
        1,
        "attribute_strings: no Region class is in the attribute-strings layer yet \
         (PLAN.md section 1), so only the typed setters are tested; \
         excluded_cases_still_differ fails when it matches",
    ),
    (
        "test_hardening_oracle.rs",
        "HARDENING_EXCLUDED",
        1,
        "corrupt dumps of the C hardening tests that the port refuses or loads \
         otherwise than the C library, each naming the stage 5 task and upstream \
         commit that fixes it, or why it stays; \
         excluded_cases_still_differ fails when one matches",
    ),
    (
        "test_hardening_oracle.rs",
        "CUT_BY_C",
        2,
        "testcorruptinput 117 and 118: C cuts the message quoting a 5000-character \
         value at 1023 characters to fit its buffer, which the port does not \
         mirror; the port's message must begin with C's",
    ),
    (
        "test_plot_frame_methods.rs",
        "CENTRE_EXCLUDED",
        9,
        "TimeFrame centre with a date Format at a gap that changes the day, \
         month or year: the port starts a day at 1 and takes the start of a \
         month or year inside the window, where C zeroes the field, a \
         divergence by decision (c-library-quirks.md, TimeFrame Centre); each \
         entry gives its reason and asserts the port's value and that C's \
         differs, and centre_excluded_cases_are_in_the_corpus fails for one \
         that has gone",
    ),
    (
        "test_plot_frame_methods.rs",
        "FIELDS_EXCLUDED",
        0,
        "empty: astFields on \"  -7 \", its two entries, matches C since upstream \
         3a32fec8 stopped AxisFields reading past a value with leading spaces; kept so \
         a newly diagnosed fields difference has a home",
    ),
    (
        "test_plot_frame_methods.rs",
        "CLOCK_GAP_LICENSED",
        9,
        "the date axes of six TimeFrames and of a CmpFrame, a permuted CmpFrame \
         and a Box holding one: their gap is measured from the current time, which \
         C and the port read at different moments, so values are compared within \
         8 ULP of the current time and the division count exactly",
    ),
    (
        "test_moccds.rs",
        "POLYGON_COVERAGE_EXCLUDED",
        2,
        "two of the twelve polygons (one with a vertex at the north pole, one at \
         longitude 90) skip the cross-check against cdshealpix polygon_coverage in \
         debug builds, because cdshealpix 0.10.2 trips its own debug assertions. \
         The self-check fails when the crate stops panicking",
    ),
    (
        "../../../web/plotter/test/compare.test.mjs",
        "PLOTTER_EXCLUDED",
        3,
        "outputs of the browser FITS plotter that differ from fplottest.f run on \
         the C library: SOLAR's heliographic rotation MatrixMap has an inverse 1 \
         to 2 ULP from C's (3 cases). \"exclusions still differ\" fails when one \
         matches C",
    ),
    (
        "test_grf.rs",
        "TEXT_WIDTH_EXCLUDED",
        3,
        "the extents of \"°\" and \"-30°\", and the box blanked under a drawn \"°\": \
         C's grf_log, written before Unicode, \
         measures text by bytes and counts the degree sign as two characters; the port \
         measures by characters, so accented labels are as wide as any other. \
         text_width_exclusions_still_differ fails when one matches C again",
    ),
    (
        "test_attr_strings.rs",
        "DUMP_EXCLUDED",
        1,
        "plot_gap0: the dump after a get of a used value whose grid fails; C's grid returns \
         before clearing the LogTicks and LogLabel it set, the port's puts them back \
         (c-library-quirks.md); the case's operations are still compared, and \
         excluded_dumps_still_differ fails when the dumps match",
    ),
    (
        "test_attr_strings.rs",
        "NO_RUST_VALUE_EXCLUDED",
        6,
        "attribute strings whose C outcome the port cannot give: gets of \
         Nobject and RefCount, which count the C library's handles \
         and allocations, and sets and clears of Invert and Report on a Frame \
         that is not a FrameSet, which stores no Mapping flags; each fails \
         with an error instead, and cases_with_no_rust_value_still_differ \
         fails when one starts to match C",
    ),
    (
        "test_mapping_attr_strings.rs",
        "NO_RUST_VALUE_EXCLUDED",
        4,
        "the set, get, test and clear of UseDefs on a ZoomMap: C stores it on \
         every Object, and a Mapping that is not a Frame or a Region stores \
         none, so the set and clear are errors and the value reads as its \
         default; cases_with_no_rust_value_still_differ fails when one starts \
         to match C",
    ),
    (
        "test_fitschan_errors.rs",
        "FITSCHAN_ERRORS_GAP_EXCLUDED",
        1,
        "error-bad-radesys: C's WcsFcRead fills the FitsStore card by card, so \
         the last of duplicate keywords wins; the port's keyword lookups take \
         the first. port_gap_cases_still_differ fails when it closes",
    ),
    (
        "test_fitschan_tab_read_oracle.rs",
        "TAB_READ_EXCLUDED",
        0,
        "empty: shared_table, its one entry, matches C since the reader makes \
         a SpecFrame for each spectral axis of a description, as C's \
         WcsSpectral does; kept so a newly diagnosed read difference has a home",
    ),
    (
        "test_fitschan_tab_read_oracle.rs",
        "PROBE_STAMP_LICENSED",
        1,
        "mixed: one IsSimp card C stamps during a merge probe it discards, the \
         same Mapping as fitschan_tab_spectral in the simplify corpus; removed \
         from C's transcript at its line, which must hold that card",
    ),
    (
        "test_fitschan_tab_read_oracle.rs",
        "ULP_LICENSED",
        0,
        "empty: celestial_iwc, its one entry, matches C since the simplifier \
         forms an inverted WinMap's shift as C's astWinTerms does; kept so a \
         newly diagnosed rounding difference has a home",
    ),
    (
        "test_wcsconv.rs",
        "ISSIMP_PLACEMENT_LICENSED",
        2,
        "C's reader reduces Mappings as it assembles them, so its cards record \
         the order that reader worked in; this port simplifies once, at the \
         end. The Mapping is the same and only which sub-Mappings were \
         momentarily a whole simplification result differs. Counts pinned on \
         both sides against the pinned oracle; every other card, Invert \
         included, is byte-compared",
    ),
    (
        "test_wcsconv.rs",
        "NATIVE_READ_EXCLUDED",
        0,
        "no skip mode: kept empty and gated against refilling",
    ),
    (
        "test_grid.rs",
        "GRID_LOG_EXCLUDED",
        0,
        "no skip mode: kept empty and gated against refilling",
    ),
    (
        "test_grid.rs",
        "GRID_LABELS_EXCLUDED",
        2,
        "cobe and hpxsky-gal, which C's own grid test leaves out \
         (skip_text_compare): each has a label tie that macOS and Linux break \
         differently; the references were drawn on Linux, where the port matches \
         them and excluded_grid_labels_match_c_on_linux compares them, so the \
         exclusion stands for the other platforms; \
         excluded_grid_labels_are_skipped_by_c keeps it to cases C skips",
    ),
    (
        "test_gridgeom.rs",
        "GRIDGEOM_EXCLUDED_OFF_LINUX",
        6,
        "the six oblique sweep rows with a Galactic grid (cyp, mer, cop, cod, \
         coo, hpx) whose grid aborts with Cvbrk on macOS: the Galactic meridian \
         through the reference point lies on the native seam and Apple's libm \
         rounds the rotated y-component to alternating signs; gated on Linux by \
         excluded_geometry_rows_pass_on_linux and off Linux by \
         excluded_geometry_rows_still_fail_off_linux",
    ),
    (
        "test_simplify_regression.rs",
        "ABANDONED_PROBE_STAMP_LICENSED",
        5,
        "one reference-only IsSimp card per fixture, which C stamped on a \
         sub-Mapping inside a merge probe it then abandoned. The probe's \
         CmpMaps are assembled by cloning, so the object it marked is one the \
         live tree still holds; owned values give each tree its own children, \
         so no probe in the port can leave a mark that outlives it \
         (docs/issues/c-library-quirks.md). Spent positionally, one line per \
         fixture, with every other line compared",
    ),
    (
        "test_simplify_regression.rs",
        "INVAB_ALIASING_LICENSED",
        2,
        "one node in each of cap_cmpmap_01 and _04 whose dump carries `Invert` \
         in C and `IsSimp` in the port. C's CombineMaps records a shared \
         child's Invert on the CmpMap it builds, which is reference-count \
         history rather than a property of the Mapping \
         (docs/issues/c-library-quirks.md). The two cards are consumed as a \
         pair at one position, so neither can go missing elsewhere unnoticed",
    ),
    (
        "test_simplify_regression.rs",
        "SHARED_INVERT_HISTORY_LICENSED",
        2,
        "two MathMaps in cap_cmpmap_02 whose dump carries `Invert = 1` in C \
         and none in the port. C's CombineMaps sets a shared component's \
         Invert while it builds a CmpMap and restores it after, so which \
         value the result dumps depends on which objects the simplification \
         kept; the port records the direction in InvA/InvB alone. Each card \
         is consumed at one position and must be spent",
    ),
    (
        "test_serialisation.rs",
        "FRAMESET_FIXTURE_EXCLUDED",
        0,
        "every wcsconv object round-trips byte-exact",
    ),
    (
        "test_transform_oracle.rs",
        "SLAMAP_ORACLE_EXCLUDED",
        0,
        "no SlaMap oracle section is excluded",
    ),
    (
        "test_transform_oracle.rs",
        "HEAD_ORACLE_EXCLUDED",
        0,
        "no head oracle section is excluded",
    ),
    (
        "test_transform_oracle.rs",
        "SIMPLIFY_ORACLE_EXCLUDED",
        0,
        "no simplify oracle section is excluded",
    ),
    (
        "test_transform_oracle.rs",
        "RTRIP_REFERENCE_GAPS_LICENSED",
        11,
        "eleven fixtures, 69 rows, where C's own recorded inverse does not \
         recover the pixel either: tnx-cheb.head and its dump (all 24 rows \
         each -- a ChebyMap has no usable inverse), tsc.head and its dump \
         (row 10, a 360 deg alias), the six quad-cube sweep headers under \
         plot/proj/ (rows 10, 16 and 22 each, the same alias over an \
         800 px, 360 deg image) and total_hi.head (row 3, an all-sky \
         corner). \
         Asserted as an exact set against the corpus with no fixture loaded, \
         and reached only after the live result has failed both the direct \
         and the aliased comparison",
    ),
    (
        "test_transform_oracle.rs",
        "FMA_SUBSTITUTIONS_LICENSED",
        0,
        "empty: holds oracle rows a generator host's compiler produced by \
         fusing a multiply-add, replaced by the unfused value C's source \
         prescribes and asserted exactly; a test fails if a recorded value \
         ever stops differing from its replacement",
    ),
    (
        "test_lsst_oracle.rs",
        "OFF_PLATFORM_DRIFT_LICENSED",
        2,
        "the LSST FrameSet's inverse transforms, as read and simplified, off the \
         capture platform only: PolyMap's iterative inverse stops once a step is \
         below the Mapping's TolInv of 1e-7 pixel, so another libm's last-bit \
         differences move where it stops, by up to 4.5e-10 pixel on Linux x86-64 \
         (CI, 2026-10-28); compared exactly on the capture platform",
    ),
    (
        "test_simplify_regression.rs",
        "NUMERIC_PLATFORM_DRIFT",
        4,
        "the two sky half-widths of \
         `cap_interval_01`'s uncertainty Box, and the two sky coordinates of \
         `cap_pointlist_01`'s re-centred uncertainty corner, whose references \
         were captured on arm64: an x86-64 build of the pinned C does not \
         reproduce their values, the port reproduces its own host's capture to \
         the last digit, and the corpus-freshness rule keeps a cross-platform \
         reference rather than replacing it. Each entry names the reference's \
         value exactly and bounds how far the port's own value may sit from \
         it, so each licence covers one line on one fixture on whichever host \
         builds it",
    ),
    (
        "test_simplify_regression.rs",
        "SERIAL_UNGATED",
        0,
        "no fixture opts out of the byte comparison: every simplified dump is \
         compared against C's `.simp` in full, and a difference fails",
    ),
    (
        "test_simplify_regression.rs",
        "ISSIMP_DISAGREEMENTS",
        3,
        "fixtures whose `IsSimp` card count differs from C's. Each differs by \
         one card C wrote inside a merge probe it then abandoned, which \
         survives on a sub-Mapping the probe shares with the live tree \
         (docs/issues/c-library-quirks.md). The byte comparison licenses all \
         three through ABANDONED_PROBE_STAMP_LICENSED, so the count is their \
         only gate — which is why the set is pinned on its own",
    ),
    (
        "test_sky_convert.rs",
        "FK_SLICE_DRIFT_LICENSED",
        318,
        "conversions through FK4 whose SlaMap FK45Z or FK54Z step runs on vectorized \
         kernels, whose sines, cosines and arctangents are each within 1 ULP of the \
         exact value where C's come from libm: compared within 1.33e-15 radian, the \
         most measured (FK_MEASURED_BOUND), each case failing if it matches C \
         exactly; no value changes between bad and good. Re-measured on macOS \
         aarch64 at f1473813, whose precession matrix changes the bits that reach \
         the FK steps: 15 cases returned to C's bits and 27 moved off them, by at \
         most 8 ULP, 6.7e-16 radian",
    ),
    (
        "test_frame_in_map_slot.rs",
        "FRAME_IN_MAP_SLOT_DECLINED",
        1,
        "one C-written dump the reader refuses, embedded in the CmpFrame \
         Mapping oracle cases: a plain Frame in a Map<n> slot. Declined by \
         decision (2026-10-13, revised 2026-11-29): a CmpFrame is a Mapping, \
         a plain Frame is not. Question, decision and artifact in \
         docs/issues/frame-in-a-mapping-slot.md",
    ),
    (
        "test_deferred_fixtures.rs",
        "UNPORTED_CLASSES",
        0,
        "empty: every class a fixture names has a loader. Its one row was \
         StcResourceProfile, which landed on 2026-10-09",
    ),
    (
        "test_transform_oracle.rs",
        "DEFERRED_LOAD",
        0,
        "empty: every fixture the oracle names loads. The table survives so \
         a fixture the reader cannot build has a home. Gated by \
         deferred_fixtures_still_fail_to_load, which fails when an entry \
         starts loading",
    ),
    (
        "test_simplify_regression.rs",
        "C_DEFECT_EXCLUDED",
        0,
        "empty. Its one entry was cheby_linear_lone_reduce, whose reference \
         recorded a C defect: PolyMap's linear MapMerge reduction read a \
         ChebyMap's coefficients without the normalisation that maps its input \
         onto [-1,1], so C returned a Mapping that disagreed with the one it \
         replaced. Upstream folded the normalisation in and the port ported it, \
         so the row is compared in full. The table survives so a newly diagnosed \
         C-side artefact has a home. Gated by c_defect_rows_still_diverge",
    ),
    (
        "test_frame_load.rs",
        "FRAME_LOAD_EXCLUDED",
        0,
        "empty: every hand-written Frame description loads as C loads it. \
         The table survives so a newly found difference has a home. Gated by \
         excluded_descriptions_still_differ",
    ),
    (
        "test_stcschan_corpus.rs",
        "CDS_MOC_EXCLUDED",
        4,
        "allsky, allsky-fillfactor, union-allsky and timeinterval-allsky: \
         Regions covering the whole sky, of which C's astAddRegion (and so \
         the port's) makes an empty Moc where the CDS moc crate gives the \
         whole sky (c-library-quirks.md). Their .moc and .fullin.moc \
         files are still compared. Gated by excluded_documents_still_disagree",
    ),
    (
        "common/stcs_corpus.rs",
        "CENTER_RULE_EXCLUDED",
        5,
        "allsky, allsky-fillfactor, union-allsky and timeinterval-allsky, \
         whose Moc C makes empty (c-library-quirks.md), and position, a \
         PointList with no area, whose Moc C makes empty too. Gated by \
         every_center_rule_exclusion_still_differs",
    ),
    (
        "test_stcschan_corpus.rs",
        "WRITES_NOTHING_EXCLUDED",
        1,
        "timeinterval-allsky: AllSky after a time sub-phrase reads as an \
         Interval whose sky axes are unbounded, which C cannot write as a \
         PositionInterval, so it writes nothing, with two warnings \
         (c-library-quirks.md). Its .out files are empty and are still \
         compared, and it is not read back. Gated by \
         documents_that_write_nothing_still_do",
    ),
    (
        "test_stcschan_corpus.rs",
        "READ_BACK_EXCLUDED",
        1,
        "position: C writes a Position sub-phrase with its position twice, \
         which its reader rejects (c-library-quirks.md); the port writes what \
         C writes. Its .out files are still compared; only the read-back is \
         left out. Gated by documents_whose_out_file_cannot_be_read_still_cannot",
    ),
    (
        "test_xmlchan_corpus.rs",
        "XML_MESSAGE_EXCLUDED",
        2,
        "unclosed-tag and unterminated-quote: XML that is not well formed, \
         whose message is quick-xml's where C's is xml.c's; the code is still \
         compared. Gated by relaxed_messages_still_differ",
    ),
    (
        "test_yamlchan_corpus.rs",
        "YAML_EXCLUDED",
        1,
        "undefined-alias: the port's YAML parser refuses an alias to an \
         undefined anchor itself (AST__LYAML), where libyaml lets C's reader \
         report it (AST__BASDF). Gated by excluded_rows_still_differ",
    ),
    (
        "test_yamlchan_corpus.rs",
        "YAML_PARSER_MESSAGE_RELAXED",
        2,
        "malformed-flow and bad-indent: YAML the parser refuses (AST__LYAML), \
         whose message names the parser, libyaml in C's .error file and saphyr \
         in the port; the code is still compared. Gated by \
         relaxed_rows_are_parser_errors",
    ),
    (
        "test_yamlchan.rs",
        "READER_BRANCHES_EXCLUDED",
        1,
        "rotate3d-phi-zero, on macOS aarch64 only: a rotate3d with phi 0 is \
         read through the rotation MatrixMap a FitsChan reads for CRVAL1 = 0, \
         CRVAL2 = -72.05 and LONPOLE = 180, whose inverse differs from C's in \
         the last bit (PLAN.md section 2). Gated by \
         excluded_reader_branches_still_differ",
    ),
    (
        "test_yamlchan_write.rs",
        "WRITE_ORACLE_EXCLUDED",
        0,
        "empty: every case of the write oracle gives what C gives. Kept so a \
         newly diagnosed difference has a home; excluded_cases_still_differ \
         fails when an entry matches",
    ),
    (
        "test_infinity_oracle.rs",
        "OFF_PLATFORM_LIBM_LICENSED",
        1,
        "the GrismMap case of the infinity oracle, off the capture platform only: \
         its values come from the C library's sines, arcsines, tangents and \
         arctangents, which another libm rounds differently, by one unit in the \
         last place in two finite values on Linux x86-64 (CI, 2026-12-16); finite \
         values compare within libm rounding, infinite and bad values exactly, \
         and every value exactly on the capture platform",
    ),
    (
        "test_infinity_oracle.rs",
        "POINT_COUNT_EXCLUDED",
        3,
        "points of simplification-corpus Mappings whose transformation of an \
         infinite coordinate depends on the other points transformed with it, as \
         it does in C: seven points of three SplineMap inverses, named by \
         direction and index, whose iteration moves converged guesses into the \
         knot domain while other points iterate (splinemap.c IterInverse). Gated \
         by point_count_excluded_mappings_still_differ",
    ),
    (
        "test_yamlchan_write.rs",
        "WRITE_READ_BACK_EXCLUDED",
        1,
        "documents of the write oracle the port reads back differently from C: \
         size-chain-120, nested 243 YAML levels deep where the port's reader \
         admits 131 (MAX_YAML_NESTING), which the port refuses and C reads. Gated \
         by excluded_read_backs_still_differ, which pins the port's AST__YAML",
    ),
    (
        "test_yamlchan_write.rs",
        "READ_BACK_ISSIMP_LICENSED",
        0,
        "documents of the write oracle whose read-back is compared without its \
         IsSimp cards, their counts pinned: none. simplify-parallel-tranmap-zoom \
         left when the port carried the records a TranMap merge writes on its \
         components back to the CmpMap that yamlchan.c ReadConcatenate keeps \
         after discarding its simplification. Gated by \
         excluded_read_backs_still_differ",
    ),
    (
        "test_yamlchan_write.rs",
        "TRANSFORM_ROUND_TRIP_EXCLUDED",
        1,
        "FrameSets whose read-back transforms points differently from the FrameSet \
         written: size-chain-120, which the port does not read back. Gated by \
         excluded_round_trips_still_differ",
    ),
    (
        "test_yamlchan_write.rs",
        "TRANSFORM_INVERSE_RELAXED",
        11,
        "FrameSets from pixel to sky coordinates of fine pixels, whose inverse \
         turns a last-place difference in a sky coordinate into 2e-16 divided by \
         the pixel scale: imaging_wcs (5e-8) and its five Indent cases, the \
         hand-built fitswcs_imaging chain (5e-9) and its two Indent cases, and \
         tanSipWcs and lsst_wcs (1e-9), whose fitted inverses are themselves \
         approximate. Forward transformations are held at 1e-12. Gated by \
         excluded_round_trips_still_differ",
    ),
    (
        "test_xmlchan_corpus.rs",
        "XML_IVOA_EXCLUDED",
        0,
        "empty: every ivoa row reads to its dump and warnings and every IVOA \
         rejected row fails as its error file says; teststc-eg7 and teststc-eg8 \
         were listed while C's dumps held values from its MathMap transforming \
         in place (c-library-quirks.md), fixed upstream at 25a8d20c. The table \
         survives so a row the port cannot read as C does has a home. Gated by \
         excluded_ivoa_rows_still_differ",
    ),
    (
        "test_xmlchan_corpus.rs",
        "XML_ROUND_TRIP_EXCLUDED",
        0,
        "empty: every Native fixture written through an XmlChan in the NATIVE \
         format reads back to the same Native dump, as C's testchanroundtrip.c, \
         whose expected failures are none, finds for C. Gated by \
         excluded_xml_round_trips_still_differ",
    ),
    (
        "test_yamlchan_native.rs",
        "NATIVE_ROUND_TRIP_EXCLUDED",
        0,
        "empty: every Native fixture written through a YamlChan in the NATIVE \
         encoding reads back to the same Native dump, as C's testchanroundtrip.c, \
         whose expected failures are none, finds for C. Gated by \
         excluded_round_trips_still_differ",
    ),
    (
        "test_yamlchan_native.rs",
        "DOC_WARNINGS_EXCLUDED",
        1,
        "document cases of the NATIVE oracle whose warnings alone are not \
         compared: truncated-in-object, whose CmpMap loader fails after C has \
         loaded its WinMap and warned of the item the WinMap left; the port \
         loads a whole description and reports nothing after a loader fails \
         (PLAN.md section 5, the order of the errors of a corrupt dump). Gated by \
         excluded_document_warnings_still_differ",
    ),
    (
        "test_xmlchan_corpus.rs",
        "XML_IVOA_CORNER_LICENSED",
        1,
        "teststc-eg4: the six X5 and X6 corner lines of its three sky Boxes \
         re-centred on the AstroCoordArea, which C's GeoCorner finds from a \
         probe point 1e-4 of the half-length away, so libm rounding grows a \
         million-fold and another platform's corner lands about 1e-12 rad \
         away; the port does the same and matches C bit for bit on Linux \
         x86_64, where the lines are held exactly, and within 1e-11 elsewhere. \
         Gated by licensed_ivoa_lines_still_need_their_tolerance",
    ),
    (
        "test_xmlchan_corpus.rs",
        "XML_EXACT_EXCLUDED",
        0,
        "empty: every corpus case is written byte for byte. The table survives so a \
         layout quick-xml's Writer cannot give has a home. Gated by relaxed_cases_still_differ",
    ),
    (
        "test_serialisation.rs",
        "ROUND_TRIP_EXCLUDED",
        2,
        "two historical MocChan dumps whose MocEnc comment the writer \
         replaces, kept out of upstream's roundtrip family for the same reason. Gated by round_trip_exclusions_still_fail",
    ),
    (
        "test_cmpframe_mapping.rs",
        "SPLIT_DUMP_EXCLUDED",
        15,
        "every single-axis split of a Mapping holding a CmpFrame: C's \
         astPickAxes gives a plain Frame for one axis, a Box's or a FrameSet's \
         axis included, and \
         returns it as the Mapping; the port a UnitMap, the design's \
         substitution. Each must differ from C's dump by exactly that \
         substitution, gated by excluded_split_dumps_still_differ",
    ),
    (
        "test_map_split_oracle.rs",
        "ISSIMP_COMPONENT_EXCLUDED",
        1,
        "a full permuted split whose simplified PermMap-and-RateMap CmpMap C \
         dumps with one IsSimp card more, on the RateMap's ZoomMap, which C's \
         RateMap merge records as simplified and the port does not carry back; \
         compared with IsSimp lines set aside, every other line byte for byte. \
         Gated by issimp_component_exclusions_still_differ",
    ),
    (
        "test_c_docs_audit.rs",
        "C_CITATIONS_UNCLEANED",
        0,
        "empty: no module's rendered docs cite C source or internal C names. \
         The table survives so a module whose clean-up has to wait has a home. \
         Gated by a_clean_module_cannot_stay_listed, which fails when a listed \
         module is clean",
    ),
];

/// Relaxations that are not a `const` at all, counted from their manifest.
///
/// Fields: description, expected count, reason.
fn manifest_relaxations() -> Vec<(&'static str, usize, &'static str)> {
    let simplify = std::fs::read_to_string(fixtures().join("simplify/cases.txt"))
        .expect("simplify manifest readable");
    let wcsconv = std::fs::read_to_string(fixtures().join("wcsconv/cases.txt"))
        .expect("wcsconv manifest readable");

    let rows = |t: &str| -> Vec<Vec<String>> {
        t.lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
            .map(|l| l.split('|').map(|f| f.trim().to_string()).collect())
            .collect()
    };

    let simp_rows = rows(&simplify);
    let skip_string_compare = simp_rows
        .iter()
        .filter(|f| f.len() > 3 && f[3] == "yes")
        .count();
    // A negative fixture names the same file as input and reference, so its
    // reference cannot carry the IsSimp card `simplify` always stamps.
    let negative_fixtures = simp_rows
        .iter()
        .filter(|f| f.len() > 2 && !f[1].is_empty() && f[1] == f[2])
        .count();
    let simp_astequal = simp_rows
        .iter()
        .filter(|f| f.len() > 3 && f[3] == "astequal")
        .count();
    let astequal = rows(&wcsconv)
        .iter()
        .filter(|f| f.iter().any(|x| x == "astequal"))
        .count();

    vec![
        (
            "simplify manifest: skip_string_compare",
            skip_string_compare,
            "upstream's own column, shared with its harness. All but two of \
             these rows are negative fixtures, whose reference is the \
             unsimplified input and so can never carry the IsSimp card \
             astSimplify stamps; upstream gives up the whole dump for them and \
             gates them in a separate _noop family, while this harness compares \
             them inline with IsSimp stripped. The two rows with a distinct \
             reference, cap_interval_01 and cap_pointlist_01, are still compared \
             here as well, because NUMERIC_PLATFORM_DRIFT can license the one \
             drifting card each rather than the whole file",
        ),
        (
            "simplify manifest: negative fixtures stripping IsSimp",
            negative_fixtures,
            "structural, not a port gap: the reference *is* the input, which \
             was never simplified. Guarded by requiring the result to carry \
             at least one card",
        ),
        (
            "simplify manifest: astequal compare mode",
            simp_astequal,
            "upstream's own column: two rows. cap_timemap_02, whose uncertainty \
             coordinates move by about 7e-12 relative under FMA contraction, and \
             offset_skyref_integrity, whose MatrixMap is MtrMult's product of two \
             rotations with off-diagonal elements that nearly cancel, so a fused \
             dot product moves them by some 50 ULP. Each dump is compared within \
             astEQUAL rather than byte for byte. The comparator honours the \
             column so the two harnesses cannot diverge on what a row asks for",
        ),
        (
            "wcsconv manifest: astequal compare mode",
            astequal,
            "FMA contraction / libm differences against x86-64 Linux captures \
             that C AST on arm64 does not reproduce either",
        ),
    ]
}

/// Count the entries in a `const NAME: &[...] = &[ ... ];` slice literal, or
/// in a JavaScript `const NAME = [ ... ];` array literal.
///
/// Top-level items are counted whatever their shape, so a flat `&[&str]` list
/// counts the same as a list of tuples.
fn count_entries(src: &str, name: &str) -> Option<usize> {
    let decl = src.find(&format!("const {name}"))?;
    // The `=` ends the type annotation, and the literal opens at the first `[`
    // after it, `&[` in Rust. Located in two steps rather than by matching
    // `= &[`, because rustfmt puts a newline between the two whenever the
    // declaration is long enough.
    let eq = src[decl..].find('=')? + decl;
    let open = src[eq..].find('[')? + eq;
    let bytes = src.as_bytes();
    let (mut depth, mut i) = (0usize, open);
    let mut items = 0usize;
    let mut item_started = false;
    let mut in_str = false;
    let mut prev_escape = false;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_str {
            if c == '\\' && !prev_escape {
                prev_escape = true;
            } else {
                if c == '"' && !prev_escape {
                    in_str = false;
                }
                prev_escape = false;
            }
        } else if c == '/' && bytes.get(i + 1) == Some(&b'/') {
            // A `//` comment runs to end of line and is not item content. The
            // per-entry justifications are exactly where a comma or a bracket
            // in prose would otherwise be read as structure.
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        } else {
            match c {
                '"' => {
                    in_str = true;
                    item_started = true;
                }
                '[' | '(' => {
                    depth += 1;
                    if depth > 1 {
                        item_started = true;
                    }
                }
                ']' | ')' => {
                    depth -= 1;
                    if depth == 0 {
                        if item_started {
                            items += 1;
                        }
                        return Some(items);
                    }
                }
                ',' if depth == 1 => {
                    if item_started {
                        items += 1;
                    }
                    item_started = false;
                }
                other if !other.is_whitespace() => item_started = true,
                _ => {}
            }
        }
        i += 1;
    }
    None
}

#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "needs the source repository")]
fn every_relaxation_is_the_size_the_ledger_says() {
    let mut wrong = Vec::new();
    for (file, name, want, _reason) in LEDGER {
        let src = std::fs::read_to_string(tests_dir().join(file))
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        match count_entries(&src, name) {
            Some(got) if got == *want => {}
            Some(got) => wrong.push(format!("{file}::{name}: {got} entries, ledger says {want}")),
            None => wrong.push(format!(
                "{file}::{name}: not found — was it renamed or removed?"
            )),
        }
    }
    for (what, got, _reason) in manifest_relaxations() {
        let want = match what {
            "simplify manifest: skip_string_compare" => 161,
            "simplify manifest: negative fixtures stripping IsSimp" => 163,
            "simplify manifest: astequal compare mode" => 2,
            "wcsconv manifest: astequal compare mode" => 15,
            other => panic!("unledgered manifest relaxation: {other}"),
        };
        if got != want {
            wrong.push(format!("{what}: {got}, ledger says {want}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "the verification ledger is out of date. Every line below is a \
         relaxation that changed size without the ledger changing with it. \
         Update this table *and* PLAN.md §6 together, with a reason:\n  {}",
        wrong.join("\n  ")
    );
}

/// Every test source the scan reads, with the name a `LEDGER` entry uses for
/// it: this crate's top-level tests by file name, the transform oracle tests
/// of `ast-oracle-tests` and `ast-bench`, and the browser plotter's Node
/// tests, by their path from here.
fn scanned_test_files() -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    for (dir, prefix, extension) in [
        (tests_dir(), "", "rs"),
        (
            tests_dir().join("../../ast-oracle-tests/tests"),
            "../../ast-oracle-tests/tests/",
            "rs",
        ),
        (
            tests_dir().join("../../ast-bench/tests"),
            "../../ast-bench/tests/",
            "rs",
        ),
        (
            tests_dir().join("../../../web/plotter/test"),
            "../../../web/plotter/test/",
            "mjs",
        ),
    ] {
        for entry in std::fs::read_dir(&dir).expect("tests dir readable") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some(extension) {
                continue;
            }
            let name = path.file_name().unwrap().to_str().unwrap();
            out.push((path.clone(), format!("{prefix}{name}")));
        }
    }
    out
}

#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "needs the source repository")]
fn no_relaxation_hides_outside_the_ledger() {
    let listed: BTreeMap<(&str, &str), ()> =
        LEDGER.iter().map(|(f, n, _, _)| ((*f, *n), ())).collect();
    // Names that read as a bypass. A `const` matching one of these must be in
    // the ledger, which is where its reason gets written down.
    // Matched as substrings, so a bare `EXCLUDED` counts as well as a
    // `NAME_EXCLUDED`.
    const MARKERS: &[&str] = &[
        "EXCLUDED",
        "LICENSED",
        "SKIPPED",
        "IGNORED",
        "DEFERRED",
        "RELAXED",
        "ALLOWED",
        "UNGATED",
        "DISAGREEMENTS",
        "DRIFT",
        "DECLINED",
        "UNTRANSFORMABLE",
        "DIVERGENCES",
    ];
    // Lists whose names match a marker but which classify rather than relax,
    // each with the test that is its gate. They take no ledger row.
    const NOT_RELAXATIONS: &[(&str, &str)] = &[
        // The IVOA readers whose element no corpus document names: a
        // classification of readers, not a relaxation of a comparison. Its
        // gate is `ungated_readers_have_no_document_and_gated_readers_have_one`.
        ("test_xmlchan_corpus.rs", "IVOA_READERS_UNGATED"),
    ];
    let mut unlisted = Vec::new();
    for (path, file) in scanned_test_files() {
        let src = std::fs::read_to_string(&path).expect("test source readable");
        for line in src.lines() {
            let Some(rest) = strip_visibility(line.trim_start()).strip_prefix("const ") else {
                continue;
            };
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            if name.is_empty() || !MARKERS.iter().any(|m| name.contains(m)) {
                continue;
            }
            if NOT_RELAXATIONS.contains(&(file.as_str(), name.as_str())) {
                continue;
            }
            if !listed.contains_key(&(file.as_str(), name.as_str())) {
                unlisted.push(format!("{file}::{name}"));
            }
        }
    }
    assert!(
        unlisted.is_empty(),
        "these look like gate relaxations and are not in the ledger. Add each \
         to LEDGER with its size and the reason it exists, and mirror it in \
         PLAN.md §6:\n  {}",
        unlisted.join("\n  ")
    );
}

/// `line` with a leading `pub` or `pub(...)` visibility and the space after it
/// removed, or `line` unchanged when it has none.
fn strip_visibility(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("pub") else {
        return line;
    };
    let rest = match rest.strip_prefix('(') {
        Some(inner) => match inner.find(')') {
            Some(end) => &inner[end + 1..],
            None => return line,
        },
        None => rest,
    };
    rest.strip_prefix(' ').unwrap_or(line)
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Shared helpers for the integration test binaries.
//!
//! Each area program that needs these declares `mod common;` once in its
//! `main.rs`, and its test files reach them through `crate::common`. Declaring
//! an item `pub` but leaving it unused in a given program trips `dead_code`,
//! so the module is annotated to allow it.
#![allow(dead_code)]

use starlink_ast::error::{AstError, ErrorCode};

pub mod blocks;
pub mod native_round_trip;
pub mod plot;
pub mod stcs_corpus;
pub mod stcs_oracle;
pub mod svg_elements;

/// Compare two native (`.ast`) serializations: byte-equal, except that a
/// number may differ in value by up to `max_ulps` ULP. This absorbs the
/// last-bit libm drift that differs between platforms (and between the Rust
/// port and the C oracle); every other byte, whitespace included, must match
/// ([`line_tokens_equivalent`]).
pub fn native_strings_equivalent(got: &str, want: &str, max_ulps: u64) -> bool {
    if got == want {
        return true;
    }
    if got.ends_with('\n') != want.ends_with('\n') {
        return false;
    }
    let mut g = got.lines();
    let mut w = want.lines();
    loop {
        match (g.next(), w.next()) {
            (None, None) => return true,
            (Some(gl), Some(wl)) if gl == wl => continue,
            (Some(gl), Some(wl)) => {
                if !line_tokens_equivalent(gl, wl, max_ulps) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// [`native_strings_equivalent`] with AST's own `astEQUAL` tolerance on
/// numeric tokens instead of a fixed ULP budget.
pub fn native_strings_astequal(got: &str, want: &str) -> bool {
    if got == want {
        return true;
    }
    if got.ends_with('\n') != want.ends_with('\n') {
        return false;
    }
    let mut g = got.lines();
    let mut w = want.lines();
    loop {
        match (g.next(), w.next()) {
            (None, None) => return true,
            (Some(gl), Some(wl)) if gl == wl => continue,
            (Some(gl), Some(wl)) => {
                if !line_tokens_astequal(gl, wl) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// Drop the `IsSimp` attribute line from a native dump.
pub fn strip_is_simp(s: &str) -> String {
    s.lines()
        .filter(|l| !l.trim_start().starts_with("IsSimp ="))
        .collect::<Vec<_>>()
        .join("\n")
}

/// True for a keyword-card line holding an `IsSimp` tag (`ISSIMP<xx>=`, where
/// `<xx>` is a two-character sequence number).
///
/// Where the tag lands inside a compound Mapping became a property of the
/// Mapping tree alone at upstream `e40e71b4`, so a difference here is a port
/// gap and not a C artifact. Callers comparing a serialized object against a
/// C-generated reference use this to drop the tag cards from both sides while
/// pinning how many each side carries.
///
/// `INVERT<xx>` used to be dropped alongside it, for the `WcsNative` shared
/// PermMap quirk. Upstream `f54ff1b7` fixed that, and the port's shape was
/// already the corrected one, so `Invert` cards are compared like any other.
/// See `docs/issues/c-library-quirks.md`.
pub fn is_issimp_tag_card(line: &str) -> bool {
    // The `.ast` text dump writes the same tag as an indented `IsSimp = 1`.
    if line.trim_start().starts_with("IsSimp =") {
        return true;
    }
    let key = line.split(['=', ' ']).next().unwrap_or("");
    key.starts_with("ISSIMP") && key.len() == 8
}

/// A line as alternating runs of whitespace and of everything else, in order.
fn runs(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut ws = None;
    for (i, c) in line.char_indices() {
        let w = c.is_whitespace();
        if ws.is_some_and(|prev| prev != w) {
            out.push(&line[start..i]);
            start = i;
        }
        ws = Some(w);
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

/// Whether two lines match under `close`: the same runs of whitespace and of
/// other text, byte for byte, except that a token both sides read as a number
/// may be written differently when its value differs and `close` accepts the
/// difference. The same value written another way (`1` and `1.0`) is a
/// formatting difference and fails. Whitespace may differ only to absorb
/// such a number's change of width in a fixed-width line, as an 80-column
/// FITS card does: some number in the line must differ, and the whitespace
/// must change in total by exactly the opposite of the numbers' width change.
fn line_matches(got: &str, want: &str, close: impl Fn(f64, f64) -> bool) -> bool {
    if got == want {
        return true;
    }
    let (g, w) = (runs(got), runs(want));
    if g.len() != w.len() {
        return false;
    }
    let (mut numbers_differ, mut ws_differ) = (false, false);
    let (mut num_width, mut ws_width) = (0isize, 0isize);
    for (g, w) in g.iter().zip(&w) {
        if g == w {
            continue;
        }
        let width = g.len() as isize - w.len() as isize;
        if g.trim().is_empty() && w.trim().is_empty() {
            ws_differ = true;
            ws_width += width;
            continue;
        }
        match (g.parse::<f64>(), w.parse::<f64>()) {
            (Ok(gv), Ok(wv)) if gv.to_bits() != wv.to_bits() && close(gv, wv) => {
                numbers_differ = true;
                num_width += width;
            }
            _ => return false,
        }
    }
    !ws_differ || (numbers_differ && ws_width == -num_width)
}

/// [`line_matches`] with numbers within `max_ulps` ULP.
pub fn line_tokens_equivalent(got: &str, want: &str, max_ulps: u64) -> bool {
    line_matches(got, want, |a, b| ulp_close(a, b, max_ulps))
}

/// [`line_matches`] with numbers within AST's `astEQUAL` tolerance.
pub fn line_tokens_astequal(got: &str, want: &str) -> bool {
    line_matches(got, want, ast_equal_close)
}

/// Port of C `astEQUAL` (object.h): `|a-b| <= max(1e5*(|a|+|b|)*DBL_EPSILON,
/// 1e-12)`. The near-zero floor (`1e-12`) matches AST's handling of ulp-scale
/// residuals that drift between macOS and Linux math libraries.
pub fn ast_equal_close(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_nan() || b.is_nan() {
        return false;
    }
    let tol = (1.0e5 * (a.abs() + b.abs()) * f64::EPSILON).max(1.0e-12);
    (a - b).abs() <= tol
}

/// True when `a` and `b` are within `max_ulps` units in the last place.
/// Differing signs (including ±0 with opposite sign bits) are never close.
pub fn ulp_close(a: f64, b: f64, max_ulps: u64) -> bool {
    if a == b {
        return true;
    }
    if a.is_nan() || b.is_nan() || a.is_sign_negative() != b.is_sign_negative() {
        return false;
    }
    a.to_bits().abs_diff(b.to_bits()) <= max_ulps
}

/// Whether the C values the oracle tests compare against were captured on this
/// platform. They come from the reference library built on macOS, where the
/// port, calling the same libm, matches them bit for bit. Setting
/// `AST_ORACLE_TOLERANT` makes macOS compare as other platforms do, to check
/// the tolerant comparisons locally.
pub fn on_capture_platform() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("AST_ORACLE_TOLERANT").is_none()
}

/// Whether this processor runs the vectorized sines, cosines and arctangents
/// with fused multiply-adds, as the C library does on the platform the C
/// values were captured on: every aarch64 one, and an x86-64 one with AVX2
/// and FMA.
pub fn kernels_are_fused() -> bool {
    #[cfg(target_arch = "x86_64")]
    let fused = is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma");
    #[cfg(not(target_arch = "x86_64"))]
    let fused = cfg!(target_arch = "aarch64");
    fused
}

/// Relative tolerance for a C value on any other platform, where libm rounds
/// some last bits differently. The largest difference the Linux CI run of
/// 2026-10-15 showed across 24 oracle tests was 3.6e-14 relative; 1e-13 keeps
/// a margin while staying far below any algorithmic difference.
pub const LIBM_RTOL: f64 = 1.0e-13;

/// Absolute floor for [`LIBM_RTOL`], for values near zero that are the small
/// difference of O(1) quantities: the same CI run's largest was 3.8e-15.
pub const LIBM_ATOL: f64 = 1.0e-14;

/// Whether `got` matches the C value `want`: exactly on the platform the C
/// values were captured on, and to within libm rounding
/// ([`LIBM_RTOL`], [`LIBM_ATOL`]) elsewhere. A bad value matches only a bad
/// value, and NaN matches nothing, as with `==`.
pub fn c_value_eq(got: f64, want: f64) -> bool {
    if got == want {
        return true;
    }
    !on_capture_platform() && within_libm_rounding(got, want)
}

/// The comparison [`c_value_eq`] makes off the capture platform: within
/// [`LIBM_RTOL`] and [`LIBM_ATOL`], with a bad value or NaN matching nothing.
pub fn within_libm_rounding(got: f64, want: f64) -> bool {
    within_tolerance(got, want, LIBM_RTOL, LIBM_ATOL)
}

/// Whether `got` is within `rtol` of `want` relatively, with the absolute
/// floor `atol`; a bad value, an infinity or a NaN matches only by equality,
/// as with `==`.
pub fn within_tolerance(got: f64, want: f64, rtol: f64, atol: f64) -> bool {
    let bad = starlink_ast::constants::BAD_VALUE;
    if !got.is_finite() || !want.is_finite() || got == bad || want == bad {
        return got == want;
    }
    (got - want).abs() <= atol + rtol * want.abs()
}

/// [`c_value_eq`] element by element, with equal lengths.
pub fn c_values_eq(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| c_value_eq(*g, *w))
}

/// Assert [`c_values_eq`], reporting both sides and `what` on failure.
#[track_caller]
pub fn assert_c_values(got: &[f64], want: &[f64], what: &str) {
    assert!(
        c_values_eq(got, want),
        "{what}: got {got:?}, C gives {want:?}"
    );
}

/// Assert [`c_text_eq`], reporting both texts and `what` on failure.
#[track_caller]
pub fn assert_c_text(got: &str, want: &str, what: &str) {
    assert!(
        c_text_eq(got, want),
        "{what}:\n--- got\n{got}\n--- C\n{want}"
    );
}

/// Whether the text `got` (a dump or report) matches the C text `want`:
/// exactly on the capture platform, and elsewhere line by line with every
/// whitespace-separated numeric token compared by [`c_value_eq`] and every
/// other token exactly.
pub fn c_text_eq(got: &str, want: &str) -> bool {
    got == want || (!on_capture_platform() && text_numbers_match(got, want, within_libm_rounding))
}

/// Whether `got` and `want` agree line by line, every whitespace-separated
/// token that parses as a number (ignoring commas and double quotes around
/// it) by `eq`, and every other token exactly.
fn text_numbers_match(got: &str, want: &str, eq: impl Fn(f64, f64) -> bool) -> bool {
    let mut g = got.lines();
    let mut w = want.lines();
    loop {
        match (g.next(), w.next()) {
            (None, None) => return true,
            (Some(gl), Some(wl)) if gl == wl => continue,
            (Some(gl), Some(wl)) => {
                let mut gt = gl.split_whitespace();
                let mut wt = wl.split_whitespace();
                loop {
                    match (gt.next(), wt.next()) {
                        (None, None) => break,
                        (Some(a), Some(b)) if a == b => continue,
                        (Some(a), Some(b)) => {
                            let num =
                                |t: &str| t.trim_matches(|c| c == ',' || c == '"').parse::<f64>();
                            match (num(a), num(b)) {
                                (Ok(x), Ok(y)) if eq(x, y) => continue,
                                _ => return false,
                            }
                        }
                        _ => return false,
                    }
                }
            }
            _ => return false,
        }
    }
}

/// How far a C-oracle case whose values go through SphMap may move from C.
///
/// SphMap computes its sines and cosines with vectorized kernels within 1 ULP
/// of C's and its arctangents within 2, so on every platform such a value can
/// differ from C's by rounding carried through the stages that follow. Each
/// test that licenses such cases sets its bound from the drift measured in
/// them: `ulps` for any value, and `atol` for a value near zero that is the
/// small difference of larger quantities, whose ULP is tiny.
#[derive(Clone, Copy, Debug)]
pub struct DriftTol {
    /// Largest difference in units in the last place.
    pub ulps: u64,
    /// Largest absolute difference.
    pub atol: f64,
}

/// Whether `got` is bit for bit the C value `want`, which can only be known
/// on the platform the C values were captured on. A test whose licensed case
/// passes this has a stale licence.
pub fn matches_c_bits(got: &[f64], want: &[f64]) -> bool {
    on_capture_platform()
        && got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(g, w)| g.to_bits() == w.to_bits())
}

/// Whether `got` is within `tol` of the C value `want`; a bad value or NaN
/// matches only itself.
///
/// Off the capture platform a value within libm rounding of C's also
/// matches, as it does for [`c_value_eq`]: `tol` is the drift measured on
/// the capture platform, and another libm moves a value that drifts no less
/// than it moves one that does not.
pub fn drift_eq(got: f64, want: f64, tol: DriftTol) -> bool {
    got == want
        || ulp_close(got, want, tol.ulps)
        || (got - want).abs() <= tol.atol
        || (!on_capture_platform() && within_libm_rounding(got, want))
}

/// [`drift_eq`] element by element, with equal lengths.
pub fn drift_values_eq(got: &[f64], want: &[f64], tol: DriftTol) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| drift_eq(*g, *w, tol))
}

/// [`c_text_eq`] for a case whose numbers drift from C's: every numeric token
/// by [`drift_eq`], every other token exactly.
pub fn drift_text_eq(got: &str, want: &str, tol: DriftTol) -> bool {
    got == want || text_numbers_match(got, want, |g, w| drift_eq(g, w, tol))
}

/// True for a KeyMap `MapSz` card line.
///
/// `MapSz` records the size C's chained hash table had grown to when the
/// KeyMap was dumped, which depends on the insertion order and on which keys
/// collided (`keymap.c:10510`, `keymap.c:2578`). Entries here live in a
/// `HashMap`, so there is no bucket table to record and the card is
/// reconstructed at dump time from the key set alone. The two values agree
/// for every population the oracle probe measured, but the card is excluded
/// from byte-exact comparisons against C-generated references because the
/// agreement is arithmetic rather than structural.
/// See `docs/issues/c-library-quirks.md`, under "KeyMap `MapSz` records
/// collision history, so identical KeyMaps can serialize differently".
pub fn is_map_sz_card(line: &str) -> bool {
    line.trim_start()
        .trim_start_matches('#')
        .trim_start()
        .starts_with("MapSz =")
}

/// The identity transformation the C test programs register for IntraMap
/// fixtures (`TestIntraTran` in `ast_tester/simplify.c`, `roundtrip.c` and
/// `ast_astequal.c`): each output coordinate copies the input coordinate of
/// the same index, bad where there is none.
struct TestIntraTran {
    name: &'static str,
    flags: starlink_ast::mappings::IntraFlags,
    purpose: &'static str,
}

impl starlink_ast::mappings::IntraTransform for TestIntraTran {
    fn name(&self) -> &str {
        self.name
    }
    fn nin(&self) -> Option<usize> {
        Some(1)
    }
    fn nout(&self) -> Option<usize> {
        Some(1)
    }
    fn flags(&self) -> starlink_ast::mappings::IntraFlags {
        self.flags
    }
    fn purpose(&self) -> &str {
        self.purpose
    }
    fn author(&self) -> &str {
        "AST test suite"
    }
    fn contact(&self) -> &str {
        "starlink-ast"
    }
    fn transform(
        &self,
        _map: &starlink_ast::mappings::IntraMap,
        input: &starlink_ast::coords::Points<'_>,
        _forward: bool,
        out: &mut starlink_ast::coords::PointsMut<'_>,
    ) -> starlink_ast::error::AstResult<()> {
        let ncoord_in = input.ncoord();
        for ip in 0..input.npoint() {
            let row = input.point(ip).to_vec();
            for (ic, v) in out.point_mut(ip).iter_mut().enumerate() {
                *v = if ic < ncoord_in {
                    row[ic]
                } else {
                    starlink_ast::constants::BAD_VALUE
                };
            }
        }
        Ok(())
    }
}

/// The four transformations the C test programs register for the IntraMap
/// simplify fixtures, with the same names, flags and descriptions.
pub fn test_intra_transforms() -> Vec<std::sync::Arc<dyn starlink_ast::mappings::IntraTransform>> {
    use starlink_ast::mappings::IntraFlags;
    let both = IntraFlags {
        simp_fi: true,
        simp_if: true,
        ..IntraFlags::default()
    };
    [
        (
            "simplifyidentity",
            both,
            "Identity IntraMap for simplify fixtures",
        ),
        (
            "simplifyidentity2",
            both,
            "Second identity IntraMap for simplify fixtures",
        ),
        (
            "nosimpfi",
            IntraFlags {
                simp_if: true,
                ..IntraFlags::default()
            },
            "IntraMap without SIMPFI for simplify fixtures",
        ),
        (
            "nosimpif",
            IntraFlags {
                simp_fi: true,
                ..IntraFlags::default()
            },
            "IntraMap without SIMPIF for simplify fixtures",
        ),
    ]
    .into_iter()
    .map(|(name, flags, purpose)| {
        std::sync::Arc::new(TestIntraTran {
            name,
            flags,
            purpose,
        }) as std::sync::Arc<dyn starlink_ast::mappings::IntraTransform>
    })
    .collect()
}

/// Read Native text with the C test programs' IntraMap transformations
/// registered, so the IntraMap fixtures load as they do for C's harnesses.
pub fn from_native_string(text: &str) -> starlink_ast::error::AstResult<starlink_ast::AnyObject> {
    let mut registry = starlink_ast::mappings::IntraRegistry::new();
    for t in test_intra_transforms() {
        registry.register(t)?;
    }
    starlink_ast::from_native_string_with(text, &registry)
}

/// The Native dump a Channel with no attributes set writes for `obj`:
/// comments included and nested objects indented, as the reference
/// fixtures were written.
pub fn native_dump(obj: &starlink_ast::AnyObject) -> starlink_ast::error::AstResult<String> {
    use starlink_ast::{Channel, NativeChannel};
    let mut ch = NativeChannel::with_string_sink();
    ch.write(obj)?;
    Ok(ch.into_string())
}

/// Whether the text `got` matches the expected text `want`.
///
/// A corpus is captured on Linux x86_64, where the text must be
/// identical.
/// On any other platform the two texts must have the same lines, and each
/// line the same tokens separated by single spaces, so that the white space,
/// trailing spaces included, is compared exactly; a token that parses as a
/// number may differ from the expected one within libm rounding
/// ([`within_libm_rounding`]), and every other token must be identical.
pub fn corpus_text_eq(got: &str, want: &str) -> bool {
    got == want
        || (!cfg!(all(target_os = "linux", target_arch = "x86_64"))
            && tokens_within_libm_rounding(got, want))
}

/// Whether `got` and `want` have the same lines and the same space-separated
/// tokens, numeric tokens agreeing within libm rounding and every other
/// token identical.
pub fn tokens_within_libm_rounding(got: &str, want: &str) -> bool {
    tokens_within(got, want, LIBM_RTOL, LIBM_ATOL)
}

/// [`tokens_within_libm_rounding`] with the tolerances `rtol` and `atol` in
/// place of libm rounding's.
pub fn tokens_within(got: &str, want: &str, rtol: f64, atol: f64) -> bool {
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split('\n').collect(), want.split('\n').collect());
    g.len() == w.len()
        && g.iter().zip(&w).all(|(gl, wl)| {
            let (gt, wt): (Vec<&str>, Vec<&str>) =
                (gl.split(' ').collect(), wl.split(' ').collect());
            gt.len() == wt.len()
                && gt.iter().zip(&wt).all(|(a, b)| {
                    a == b
                        || matches!(
                            (a.parse::<f64>(), b.parse::<f64>()),
                            (Ok(x), Ok(y)) if within_tolerance(x, y, rtol, atol)
                        )
                })
        })
}

/// [`corpus_text_eq`] for one line of a corpus text whose values C computes
/// through a step that amplifies libm rounding: identical on Linux x86_64,
/// and within `rtol` (with [`LIBM_ATOL`]) elsewhere, where the line's other
/// tokens must still be identical.
pub fn corpus_line_within(got: &str, want: &str, rtol: f64) -> bool {
    got == want
        || (!cfg!(all(target_os = "linux", target_arch = "x86_64"))
            && tokens_within(got, want, rtol, LIBM_ATOL))
}

/// Assert [`corpus_text_eq`], reporting both texts and `what` on failure.
#[track_caller]
pub fn assert_corpus_text(got: &str, want: &str, what: &str) {
    assert!(
        corpus_text_eq(got, want),
        "{what}:\n--- got\n{got}\n--- expected\n{want}"
    );
}

/// The C name of an error code a corpus `.error` file records.
pub fn c_name(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Badin => "AST__BADIN",
        ErrorCode::Bgwrd => "AST__BGWRD",
        ErrorCode::Mpker => "AST__MPKER",
        ErrorCode::Attin => "AST__ATTIN",
        ErrorCode::Inter => "AST__INTER",
        ErrorCode::Xmlcm => "AST__XMLCM",
        ErrorCode::Xmlwf => "AST__XMLWF",
        ErrorCode::Yaml => "AST__YAML",
        ErrorCode::Lyaml => "AST__LYAML",
        ErrorCode::Basdf => "AST__BASDF",
        ErrorCode::Byaml => "AST__BYAML",
        ErrorCode::Notmp => "AST__NOTMP",
        ErrorCode::Mpger => "AST__MPGER",
        ErrorCode::Mpper => "AST__MPPER",
        ErrorCode::Badat => "AST__BADAT",
        ErrorCode::Badni => "AST__BADNI",
        ErrorCode::Noyaml => "AST__NOYAML",
        ErrorCode::Ncpin => "AST__NCPIN",
        ErrorCode::Innco => "AST__INNCO",
        ErrorCode::Badbx => "AST__BADBX",
        ErrorCode::Intrd => "AST__INTRD",
        ErrorCode::Mtrmt => "AST__MTRMT",
        ErrorCode::Objin => "AST__OBJIN",
        ErrorCode::Wrerr => "AST__WRERR",
        ErrorCode::Zoomi => "AST__ZOOMI",
        ErrorCode::Lderr => "AST__LDERR",
        ErrorCode::Ocluk => "AST__OCLUK",
        other => panic!("no C name recorded for {other:?}; add it to c_name"),
    }
}

/// The text of an `.error` file for `err`.
pub fn error_text(err: &AstError) -> String {
    format!("{}\n{}\n", c_name(err.code()), err.message())
}

/// The names of the methods declared at the top level of the block that
/// starts at `header` in `text`, such as an `impl` block or a trait
/// definition read from a source file.
pub fn impl_method_names(text: &str, header: &str) -> std::collections::BTreeSet<String> {
    let start = text
        .find(header)
        .unwrap_or_else(|| panic!("{header} not found"));
    let mut depth = 0_i32;
    let mut names = std::collections::BTreeSet::new();
    for line in text[start..].lines() {
        let in_comment_line = line.trim_start().starts_with("//");
        if depth == 1 && !in_comment_line {
            if let Some(rest) = line.trim_start().strip_prefix("fn ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                names.insert(name);
            }
        }
        if !in_comment_line {
            depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if depth == 0 && line.contains('}') {
                break;
            }
        }
    }
    names
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Comparing two SVG drawings element for element.
//!
//! The parser reads the subset of SVG that the C library's logging
//! graphics and the port's `SvgGrf` write, one element per line: polylines,
//! circles, polygons and texts. The XML declaration, the `<svg>` tag, the
//! `<rect>` background and the closing `</svg>` are skipped; any other line
//! is a parse failure, so nothing either side draws goes uncompared.
//!
//! The comparison is a multiset match, ignoring order: every element of one
//! drawing must pair with a distinct element of the other of the same kind,
//! with every position (each point of a polyline or polygon, a circle's
//! centre, a text's reference point) within one pixel in x and in y, a text's
//! angle and font size within one unit, and everything else equal: the
//! number of points, the stroke, stroke width, fill and radius, and a text's
//! string, anchor and baseline.
//!
//! The tolerance of one is why both sides can be compared at all: each
//! rounds a value computed in floating point to a whole pixel, degree or
//! font size, and a value within rounding error of a half-integer can round
//! either way on either side. Any difference of two or more is a real one.
//!
//! Each line is `trim_end`ed before it is read, so trailing whitespace after
//! an element is invisible here, and a text's `font-family` is never read, so
//! it is not compared: it names the font the viewer substitutes, and neither
//! side computes it from the drawing.

use std::fmt;

/// The kind of an SVG element and what it carries besides its positions.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// `<polyline>`, with its stroke colour and stroke width.
    Polyline { stroke: String, width: String },
    /// `<circle>`, with its radius and fill.
    Circle { r: String, fill: String },
    /// `<polygon>`, with its fill.
    Polygon { fill: String },
    /// `<text>`, with its string (as written, escaped), font size, fill,
    /// anchor, baseline and angle (0 when it has no rotation).
    Text {
        text: String,
        font_size: i32,
        fill: String,
        anchor: String,
        baseline: String,
        angle: i32,
    },
}

/// One SVG element, from its line of a drawing.
#[derive(Debug, Clone)]
pub struct Element {
    /// The line number, from 1.
    pub line: usize,
    /// The line as written.
    pub source: String,
    /// The kind and its non-positional values.
    pub kind: Kind,
    /// The positions: a polyline's or polygon's points, a circle's centre,
    /// a text's reference point.
    pub points: Vec<(i32, i32)>,
}

impl fmt::Display for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.source)
    }
}

/// The value of the attribute `name` of the element on `line`.
fn attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = line.find(&key)? + key.len();
    let end = start + line[start..].find('"')?;
    Some(&line[start..end])
}

fn required<'a>(line: &'a str, name: &str, n: usize) -> &'a str {
    attr(line, name).unwrap_or_else(|| panic!("line {n}: no {name} in {line}"))
}

fn int(text: &str, n: usize) -> i32 {
    text.parse()
        .unwrap_or_else(|_| panic!("line {n}: {text:?} is not an integer"))
}

/// The `x,y` pairs of a `points` attribute, each followed by a space.
fn points(text: &str, n: usize) -> Vec<(i32, i32)> {
    text.split_whitespace()
        .map(|pair| {
            let (x, y) = pair
                .split_once(',')
                .unwrap_or_else(|| panic!("line {n}: bad point {pair:?}"));
            (int(x, n), int(y, n))
        })
        .collect()
}

/// The elements of `svg`, in order.
///
/// # Panics
///
/// On any line that is not one of the elements, or the header lines,
/// both sides write.
pub fn parse(svg: &str) -> Vec<Element> {
    let mut elements = Vec::new();
    for (i, source) in svg.lines().enumerate() {
        let n = i + 1;
        let line = source.trim_end();
        let kind_points = if line.starts_with("<?xml ")
            || line.starts_with("<svg ")
            || line.starts_with("<rect ")
            || line == "</svg>"
        {
            continue;
        } else if line.starts_with("<polyline ") {
            (
                Kind::Polyline {
                    stroke: required(line, "stroke", n).to_string(),
                    width: required(line, "stroke-width", n).to_string(),
                },
                points(required(line, "points", n), n),
            )
        } else if line.starts_with("<circle ") {
            (
                Kind::Circle {
                    r: required(line, "r", n).to_string(),
                    fill: required(line, "fill", n).to_string(),
                },
                vec![(
                    int(required(line, "cx", n), n),
                    int(required(line, "cy", n), n),
                )],
            )
        } else if line.starts_with("<polygon ") {
            (
                Kind::Polygon {
                    fill: required(line, "fill", n).to_string(),
                },
                points(required(line, "points", n), n),
            )
        } else if line.starts_with("<text ") {
            let open_end = line
                .find('>')
                .unwrap_or_else(|| panic!("line {n}: unterminated text tag"));
            let tag = &line[..open_end];
            let text = line[open_end + 1..]
                .strip_suffix("</text>")
                .unwrap_or_else(|| panic!("line {n}: text not closed on its line"));
            let (x, y) = (int(required(tag, "x", n), n), int(required(tag, "y", n), n));
            let angle = match attr(tag, "transform") {
                None => 0,
                Some(t) => {
                    let args = t
                        .strip_prefix("rotate(")
                        .and_then(|t| t.strip_suffix(')'))
                        .unwrap_or_else(|| panic!("line {n}: transform {t:?}"));
                    let a: Vec<i32> = args.split(',').map(|v| int(v, n)).collect();
                    assert_eq!(
                        a[1..],
                        [x, y],
                        "line {n}: rotation not about the reference point"
                    );
                    a[0]
                }
            };
            (
                Kind::Text {
                    text: text.to_string(),
                    font_size: int(required(tag, "font-size", n), n),
                    fill: required(tag, "fill", n).to_string(),
                    anchor: required(tag, "text-anchor", n).to_string(),
                    baseline: required(tag, "dominant-baseline", n).to_string(),
                    angle,
                },
                vec![(x, y)],
            )
        } else {
            panic!("line {n}: not an element this comparator reads: {line}");
        };
        elements.push(Element {
            line: n,
            source: line.to_string(),
            kind: kind_points.0,
            points: kind_points.1,
        });
    }
    elements
}

/// How far apart two elements of the same kind and shape are: the largest
/// difference of any position coordinate, angle or font size; `None` when
/// they differ in kind, number of points, or any value compared exactly.
fn distance(a: &Element, b: &Element) -> Option<i32> {
    if a.points.len() != b.points.len() {
        return None;
    }
    let mut d = a
        .points
        .iter()
        .zip(&b.points)
        .map(|(p, q)| (p.0 - q.0).abs().max((p.1 - q.1).abs()))
        .max()
        .unwrap_or(0);
    match (&a.kind, &b.kind) {
        (
            Kind::Text {
                text: t1,
                font_size: f1,
                fill: c1,
                anchor: a1,
                baseline: b1,
                angle: r1,
            },
            Kind::Text {
                text: t2,
                font_size: f2,
                fill: c2,
                anchor: a2,
                baseline: b2,
                angle: r2,
            },
        ) => {
            if (t1, c1, a1, b1) != (t2, c2, a2, b2) {
                return None;
            }
            d = d.max((f1 - f2).abs()).max((r1 - r2).abs());
        }
        (k1, k2) => {
            if k1 != k2 {
                return None;
            }
        }
    }
    Some(d)
}

/// How near two elements are for a report: their distance, or a large
/// number for each way they differ beyond it.
fn nearness(a: &Element, b: &Element) -> i64 {
    if let Some(d) = distance(a, b) {
        return i64::from(d);
    }
    if std::mem::discriminant(&a.kind) != std::mem::discriminant(&b.kind) {
        return i64::MAX;
    }
    let mut cost = 1_000_000 * (a.points.len() as i64 - b.points.len() as i64).abs();
    cost += a
        .points
        .iter()
        .zip(&b.points)
        .map(|(p, q)| i64::from((p.0 - q.0).abs() + (p.1 - q.1).abs()))
        .sum::<i64>();
    if let (Kind::Text { text: t1, .. }, Kind::Text { text: t2, .. }) = (&a.kind, &b.kind) {
        if t1 != t2 {
            cost += 10_000;
        }
    }
    cost + 1_000
}

/// Find an augmenting path for `want[w]` in the match of `candidates`.
fn augment(
    w: usize,
    candidates: &[Vec<usize>],
    got_match: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    for &g in &candidates[w] {
        if seen[g] {
            continue;
        }
        seen[g] = true;
        if got_match[g].is_none_or(|other| augment(other, candidates, got_match, seen)) {
            got_match[g] = Some(w);
            return true;
        }
    }
    false
}

/// Every element of `got` and `want` left unmatched by the largest match
/// pairing elements within the tolerance, each with the nearest element of
/// the other drawing, as one line of text each. Empty when the drawings
/// match.
pub fn differences(got: &str, want: &str) -> Vec<String> {
    let got = parse(got);
    let want = parse(want);
    // Each want element's candidates, nearest first, so that the simple
    // augmenting search tries the likeliest pairing first.
    let candidates: Vec<Vec<usize>> = want
        .iter()
        .map(|w| {
            let mut c: Vec<(i32, usize)> = got
                .iter()
                .enumerate()
                .filter_map(|(i, g)| distance(g, w).filter(|&d| d <= 1).map(|d| (d, i)))
                .collect();
            c.sort();
            c.into_iter().map(|(_, i)| i).collect()
        })
        .collect();
    let mut got_match: Vec<Option<usize>> = vec![None; got.len()];
    for w in 0..want.len() {
        let mut seen = vec![false; got.len()];
        augment(w, &candidates, &mut got_match, &mut seen);
    }
    let mut want_matched = vec![false; want.len()];
    for w in got_match.iter().flatten() {
        want_matched[*w] = true;
    }

    let nearest = |e: &Element, others: &[Element]| -> String {
        others
            .iter()
            .min_by_key(|o| nearness(e, o))
            .filter(|o| nearness(e, o) != i64::MAX)
            .map_or_else(
                || "no element of its kind".to_string(),
                |o| match distance(e, o) {
                    Some(d) => format!("nearest {o}, {d} apart"),
                    None => format!("nearest {o}"),
                },
            )
    };
    let mut report = Vec::new();
    for (w, e) in want.iter().enumerate() {
        if !want_matched[w] {
            report.push(format!("expected {e} unmatched; {}", nearest(e, &got)));
        }
    }
    for (g, e) in got.iter().enumerate() {
        if got_match[g].is_none() {
            report.push(format!("got {e} unmatched; {}", nearest(e, &want)));
        }
    }
    report
}

/// Assert that `got` draws what `want` draws, element for element within
/// the tolerance, reporting every unmatched element.
pub fn assert_svg_matches(got: &str, want: &str, what: &str) {
    let diffs = differences(got, want);
    assert!(
        diffs.is_empty(),
        "{what}: {} unmatched elements\n  {}",
        diffs.len(),
        diffs.join("\n  ")
    );
}

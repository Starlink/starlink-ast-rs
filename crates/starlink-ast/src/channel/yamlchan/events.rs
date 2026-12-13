// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The YAML event layer of a [`YamlChan`](super::YamlChan) read.
//!
//! An [`EventReader`] feeds the YAML parser from a Channel's line source and
//! hands back the parser's events as [`YamlEvent`]s, the port's own type, so
//! that no other file needs to name the parser.
//!
//! The parser is fed lazily, one source line at a time, and only when it needs
//! more characters.
//! Empty lines are dropped and a newline is appended to each line that is
//! kept.
//!
//! An anchor or alias is given by its name, as written in the document.

// C: yamlchan.c `AstYamlReader` (:6446) does the same for the YAML library C
// drives: one line at a time, empty lines dropped, a newline appended, and
// the end of input handed over once. `YamlEventType` (:19956) names the event
// types.
//
// Anchor names. saphyr-parser 0.4.1 reports an anchor as a number, not a name:
// its `Parser::register_anchor` (parser.rs:861) gives each anchor token a new
// number, counting up from 1, and an alias the number of the latest anchor of
// its name. The names are recovered from the characters handed to the parser:
//
// - Every event that carries an anchor number is made by `Parser::parse_node`
//   (parser.rs:871-970), whose span starts at `start_mark`, the start of the
//   first token of the node (parser.rs:880, :1023). With an anchor, that token
//   is either the anchor or a tag followed by the anchor (parser.rs:897-926).
// - An anchor token is `&` and then the characters `is_anchor_char` accepts
//   (scanner.rs `scan_anchor`, :1513; char_traits.rs:106).
// - A tag token followed by an anchor token ends at the first blank or line
//   break: `scan_tag` (scanner.rs:1207) takes only URI characters, which
//   include no blank or break, and accepts the tag only if a blank, a break or,
//   in a flow collection, a flow indicator follows; a flow indicator is a token
//   of its own, so a tag ended by one is not followed by an anchor. Between the
//   two tokens `scan_to_next_token` (scanner.rs:880-925) skips only blanks,
//   line breaks and comments.
// - An alias event is made by `parse_node` too, with the span of the alias
//   token, `*` and the name (parser.rs:880-892).
// - A marker's index counts characters from the start of the input
//   (scanner.rs Marker, :64), which is the order `LineChars` hands them out.
//
// Each step is checked as it is taken: a character that is not where the
// parser's account puts it is an internal error, never a guess.
//
// How long characters are kept. The span of each event starts no earlier than
// that of the event before it, so once an event has been delivered no later
// event can need a character before the start of its span, and those are
// forgotten. The span starts never decrease because:
// - every event's span is that of a token the parser takes from the scanner's
//   queue (or that span's end, or the scanner's position at the end of the
//   input), and an event is never made from a token earlier in the queue than
//   one an earlier event was made from (parser.rs:650-1282; the empty scalars
//   at :839, :1044, :1053, :1079, :1088, :1126, :1134, :1161, :1180, :1241,
//   :1274, :1296, :1314 and :1322 take the span of the token just skipped or
//   about to be read, and `flow_sequence_entry_mapping_end` (:1328) the end of
//   the token after the value indicator);
// - the queue is in the order of the tokens' positions: the scanner inserts
//   the tokens it decides on late, a simple key's KEY and its FLOW- or
//   BLOCK-MAPPING-START, immediately before the key's first token and with
//   that token's start as their position (scanner.rs `save_simple_key`,
//   :2791, `fetch_value`, :2603-2661, and `roll_indent`, :2708); and a node's
//   event starts at its first property, which is no later than its content
//   (parser.rs:879).
// The characters kept are therefore those from the start of the latest event
// to the parser's read position: the latest event's own text, which for a
// scalar is the whole scalar, and the parser's lookahead, which is at most the
// rest of that line and the next one for the line-by-line YAML of a WCS.
// An event starting before the first character kept would find no anchor
// there and fail as an internal error, not misread a name.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::vec;

use saphyr_parser::input::BufferedInput;
use saphyr_parser::{Event, Parser, ScalarStyle, Span};

use super::Source;
use crate::error::{AstError, AstResult, ErrorCode};

/// One event of the YAML parser.
///
/// An anchor or alias carries the anchor's name as written in the document.
/// A tag is the tag's handle and suffix joined, which is the tag with its
/// handle resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum YamlEvent {
    StreamStart,
    StreamEnd,
    DocumentStart,
    DocumentEnd,
    MappingStart {
        anchor: Option<String>,
        tag: Option<String>,
    },
    MappingEnd,
    SequenceStart {
        anchor: Option<String>,
        tag: Option<String>,
    },
    SequenceEnd,
    Scalar {
        anchor: Option<String>,
        tag: Option<String>,
        value: String,
        /// Whether the scalar is single- or double-quoted.
        quoted: bool,
    },
    Alias {
        anchor: String,
    },
}

impl YamlEvent {
    /// The name of the event's type, as C's YAML library names it.
    pub(super) fn c_name(&self) -> &'static str {
        match self {
            YamlEvent::StreamStart => "YAML_STREAM_START_EVENT",
            YamlEvent::StreamEnd => "YAML_STREAM_END_EVENT",
            YamlEvent::DocumentStart => "YAML_DOCUMENT_START_EVENT",
            YamlEvent::DocumentEnd => "YAML_DOCUMENT_END_EVENT",
            YamlEvent::MappingStart { .. } => "YAML_MAPPING_START_EVENT",
            YamlEvent::MappingEnd => "YAML_MAPPING_END_EVENT",
            YamlEvent::SequenceStart { .. } => "YAML_SEQUENCE_START_EVENT",
            YamlEvent::SequenceEnd => "YAML_SEQUENCE_END_EVENT",
            YamlEvent::Scalar { .. } => "YAML_SCALAR_EVENT",
            YamlEvent::Alias { .. } => "YAML_ALIAS_EVENT",
        }
    }
}

/// The characters handed to the parser that may still hold an anchor name:
/// those from index `base` on.
#[derive(Default)]
struct CharLog {
    base: usize,
    chars: VecDeque<char>,
}

impl CharLog {
    /// The character at `index`, counted from the start of the input.
    fn get(&self, index: usize) -> Option<char> {
        index
            .checked_sub(self.base)
            .and_then(|i| self.chars.get(i).copied())
    }

    /// Forget the characters before `index`.
    fn forget_before(&mut self, index: usize) {
        while self.base < index && self.chars.pop_front().is_some() {
            self.base += 1;
        }
    }
}

/// The characters of a source, delivered one line at a time and only as the
/// parser asks for them.
struct LineChars<'a> {
    source: &'a mut dyn LineSource,
    verbose: bool,
    /// Whether the source has returned `None`; it is not asked again.
    ended: bool,
    /// The characters of the line being delivered, newline included.
    line: vec::IntoIter<char>,
    /// A record of the characters delivered, shared with the [`EventReader`].
    log: Rc<RefCell<CharLog>>,
}

impl Iterator for LineChars<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        loop {
            if let Some(c) = self.line.next() {
                self.log.borrow_mut().chars.push_back(c);
                return Some(c);
            }
            if self.ended {
                return None;
            }
            // The line is used up. Take the next one that is not empty.
            let text = loop {
                let Some(text) = self.source.read_line() else {
                    self.ended = true;
                    return None;
                };
                if !text.is_empty() {
                    break text;
                }
            };
            if self.verbose {
                println!("{text}");
            }
            let mut chars: Vec<char> = text.chars().collect();
            chars.push('\n');
            self.line = chars.into_iter();
        }
    }
}

/// Where an [`EventReader`] takes its lines from: a [`Source`], or the text
/// a Channel reads.
pub(super) trait LineSource {
    /// The next line, without its line terminator, or `None` at the end of
    /// the text.
    fn read_line(&mut self) -> Option<String>;
}

impl<T: Source + ?Sized> LineSource for T {
    fn read_line(&mut self) -> Option<String> {
        Source::read_line(self)
    }
}

/// Reads YAML events from a line source.
pub(super) struct EventReader<'a> {
    parser: Parser<'a, BufferedInput<LineChars<'a>>>,
    /// Whether the stream has ended or failed, after which no event is left.
    done: bool,
    /// The characters handed to the parser, for reading anchor names.
    log: Rc<RefCell<CharLog>>,
    /// The name of each anchor the parser has numbered.
    names: HashMap<usize, String>,
}

impl<'a> EventReader<'a> {
    /// A reader of the events of the YAML in `source`.
    ///
    /// If `verbose` is true each line is printed to standard output as it is
    /// read from `source`.
    pub(super) fn new(source: &'a mut dyn LineSource, verbose: bool) -> Self {
        let log = Rc::new(RefCell::new(CharLog::default()));
        let chars = LineChars {
            source,
            verbose,
            ended: false,
            line: Vec::new().into_iter(),
            log: Rc::clone(&log),
        };
        EventReader {
            parser: Parser::new_from_iter(chars),
            done: false,
            log,
            names: HashMap::new(),
        }
    }

    /// The next event.
    ///
    /// A YAML error is reported as [`ErrorCode::Lyaml`].
    /// Asking for an event after [`YamlEvent::StreamEnd`], or after an error,
    /// is an internal error, [`ErrorCode::Inter`].
    pub(super) fn next(&mut self) -> AstResult<YamlEvent> {
        if self.done {
            return Err(past_the_end());
        }
        let (event, span) = match self.parser.next_event() {
            Some(Ok(item)) => item,
            Some(Err(e)) => {
                self.done = true;
                return Err(AstError::new(
                    ErrorCode::Lyaml,
                    format!("astRead(YamlChan): saphyr parse error:\n{e}"),
                ));
            }
            None => {
                self.done = true;
                return Err(past_the_end());
            }
        };
        let start = span.start.index();
        let event = match event {
            Event::StreamStart => YamlEvent::StreamStart,
            Event::StreamEnd => {
                self.done = true;
                YamlEvent::StreamEnd
            }
            Event::DocumentStart(_) => YamlEvent::DocumentStart,
            Event::DocumentEnd => YamlEvent::DocumentEnd,
            Event::MappingStart(anchor, tag) => YamlEvent::MappingStart {
                anchor: self.anchor_name(anchor, &span)?,
                tag: tag.map(|t| format!("{}{}", t.handle, t.suffix)),
            },
            Event::MappingEnd => YamlEvent::MappingEnd,
            Event::SequenceStart(anchor, tag) => YamlEvent::SequenceStart {
                anchor: self.anchor_name(anchor, &span)?,
                tag: tag.map(|t| format!("{}{}", t.handle, t.suffix)),
            },
            Event::SequenceEnd => YamlEvent::SequenceEnd,
            Event::Scalar(value, style, anchor, tag) => YamlEvent::Scalar {
                anchor: self.anchor_name(anchor, &span)?,
                tag: tag.map(|t| format!("{}{}", t.handle, t.suffix)),
                value: value.into_owned(),
                quoted: matches!(style, ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted),
            },
            Event::Alias(anchor) => YamlEvent::Alias {
                anchor: self.alias_name(anchor, &span)?,
            },
            Event::Nothing => {
                self.done = true;
                return Err(AstError::new(
                    ErrorCode::Inter,
                    "astRead(YamlChan): the YAML parser returned no event.",
                ));
            }
        };
        self.log.borrow_mut().forget_before(start);
        Ok(event)
    }

    /// The name of the anchor the parser numbered `id`, on the node whose
    /// event has the span `span`, or `None` if `id` is 0, which means no
    /// anchor.
    fn anchor_name(&mut self, id: usize, span: &Span) -> AstResult<Option<String>> {
        if id == 0 {
            return Ok(None);
        }
        let start = span.start.index();
        let name = {
            let log = self.log.borrow();
            let mut i = start;
            if log.get(i) == Some('!') {
                // Past the tag, and the blanks, line breaks and comments
                // after it.
                while log.get(i).is_some_and(|c| !is_blank_or_break(c)) {
                    i += 1;
                }
                loop {
                    match log.get(i) {
                        Some(c) if is_blank_or_break(c) => i += 1,
                        Some('#') => {
                            while log.get(i).is_some_and(|c| !is_break(c)) {
                                i += 1;
                            }
                        }
                        _ => break,
                    }
                }
            }
            if log.get(i) != Some('&') {
                return Err(anchor_not_found(start));
            }
            name_after(&log, i + 1)
        };
        if name.is_empty() {
            return Err(anchor_not_found(start));
        }
        self.names.insert(id, name.clone());
        Ok(Some(name))
    }

    /// The name of the anchor the parser numbered `id`, for the alias event
    /// whose span is `span`.
    fn alias_name(&mut self, id: usize, span: &Span) -> AstResult<String> {
        let start = span.start.index();
        let written = {
            let log = self.log.borrow();
            (log.get(start) == Some('*')).then(|| name_after(&log, start + 1))
        };
        match (self.names.get(&id), written) {
            (Some(name), Some(written)) if *name == written => Ok(written),
            _ => Err(anchor_not_found(start)),
        }
    }
}

/// The name that starts at index `i` of `log`: the characters up to the
/// first that cannot be part of an anchor name.
// saphyr-parser char_traits.rs `is_anchor_char` (:106): neither a blank, a
// line break, a NUL, a byte order mark nor a flow indicator.
fn name_after(log: &CharLog, mut i: usize) -> String {
    let mut name = String::new();
    while let Some(c) = log.get(i) {
        if is_blank_or_break(c) || matches!(c, '\0' | '\u{feff}' | ',' | '[' | ']' | '{' | '}') {
            break;
        }
        name.push(c);
        i += 1;
    }
    name
}

/// A YAML line break, as the parser recognizes one.
fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\r')
}

/// A YAML blank or line break, as the parser recognizes one.
fn is_blank_or_break(c: char) -> bool {
    matches!(c, ' ' | '\t') || is_break(c)
}

fn anchor_not_found(index: usize) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "astRead(YamlChan): the YAML anchor or alias at character {index} could not be \
             read (internal AST programming error)."
        ),
    )
}

fn past_the_end() -> AstError {
    AstError::new(
        ErrorCode::Inter,
        "astRead(YamlChan): no YAML event is left in the stream.",
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const HEADER: [&str; 8] = [
        "#ASDF 1.0.0",
        "#ASDF_STANDARD 1.5.0",
        "%YAML 1.1",
        "%TAG ! tag:stsci.edu:asdf/",
        "--- !core/asdf-1.1.0",
        "a: &x [1, 2]",
        "b: *x",
        "...",
    ];

    /// A source of the given lines that counts how many have been read.
    struct CountingSource {
        lines: Vec<String>,
        pos: usize,
        count: Arc<AtomicUsize>,
        /// Every call of `read_line`, including those that return `None`.
        calls: Arc<AtomicUsize>,
    }

    impl CountingSource {
        fn new(lines: &[&str]) -> (Self, Arc<AtomicUsize>) {
            let count = Arc::new(AtomicUsize::new(0));
            let source = CountingSource {
                lines: lines.iter().map(|l| (*l).to_string()).collect(),
                pos: 0,
                count: Arc::clone(&count),
                calls: Arc::new(AtomicUsize::new(0)),
            };
            (source, count)
        }
    }

    impl Source for CountingSource {
        fn read_line(&mut self) -> Option<String> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let line = self.lines.get(self.pos)?.clone();
            self.pos += 1;
            self.count.store(self.pos, Ordering::Relaxed);
            Some(line)
        }
    }

    /// Removes a directory tree when dropped.
    struct RemoveDir(std::path::PathBuf);

    impl Drop for RemoveDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn events_of(lines: &[&str]) -> AstResult<Vec<YamlEvent>> {
        let (mut source, _) = CountingSource::new(lines);
        let mut reader = EventReader::new(&mut source, false);
        let mut events = Vec::new();
        loop {
            let event = reader.next()?;
            let end = event == YamlEvent::StreamEnd;
            events.push(event);
            if end {
                return Ok(events);
            }
        }
    }

    fn scalar(value: &str) -> YamlEvent {
        YamlEvent::Scalar {
            anchor: None,
            tag: None,
            value: value.to_string(),
            quoted: false,
        }
    }

    fn small_document_events() -> Vec<YamlEvent> {
        vec![
            YamlEvent::StreamStart,
            YamlEvent::DocumentStart,
            YamlEvent::MappingStart {
                anchor: None,
                tag: Some("tag:stsci.edu:asdf/core/asdf-1.1.0".to_string()),
            },
            scalar("a"),
            YamlEvent::SequenceStart {
                anchor: Some("x".to_string()),
                tag: None,
            },
            scalar("1"),
            scalar("2"),
            YamlEvent::SequenceEnd,
            scalar("b"),
            YamlEvent::Alias {
                anchor: "x".to_string(),
            },
            YamlEvent::MappingEnd,
            YamlEvent::DocumentEnd,
            YamlEvent::StreamEnd,
        ]
    }

    #[test]
    fn events_of_a_small_document() {
        let events = events_of(&HEADER).unwrap();
        assert_eq!(events, small_document_events());
        let names: Vec<_> = events.iter().map(YamlEvent::c_name).collect();
        assert_eq!(names[0], "YAML_STREAM_START_EVENT");
        assert_eq!(names[2], "YAML_MAPPING_START_EVENT");
        assert_eq!(names[9], "YAML_ALIAS_EVENT");
        assert_eq!(names[3], "YAML_SCALAR_EVENT");
        assert_eq!(names[4], "YAML_SEQUENCE_START_EVENT");
    }

    /// A document of `n` mapping items, each on a line of its own, one of
    /// them a sequence, and no anchor.
    fn long_document(n: usize) -> Vec<String> {
        let mut lines = vec!["%YAML 1.1".to_string(), "---".to_string()];
        for i in 0..n {
            lines.push(format!("key{i}: value {i}"));
        }
        lines.push("seq:".to_string());
        lines.push("  - 1".to_string());
        lines.push("  - 2".to_string());
        lines
    }

    #[test]
    fn characters_are_kept_only_as_long_as_an_event_may_need_them() {
        let lines = long_document(5000);
        let longest = lines.iter().map(|l| l.chars().count() + 1).max().unwrap();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (mut source, _) = CountingSource::new(&refs);
        let mut reader = EventReader::new(&mut source, false);
        let mut most = 0;
        let mut count = 0;
        loop {
            let event = reader.next().unwrap();
            most = most.max(reader.log.borrow().chars.len());
            count += 1;
            if event == YamlEvent::StreamEnd {
                break;
            }
        }
        assert!(count > 10_000, "{count}");
        // The latest event's line and the parser's lookahead into the next.
        assert!(most <= 2 * longest, "{most} characters kept");
    }

    #[test]
    fn an_anchor_after_a_long_stretch_is_named() {
        let mut lines = long_document(5000);
        lines.push("late: &late_one !<tag:x> {a: 1}".to_string());
        lines.push("again: *late_one".to_string());
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(
            anchors_of(&refs),
            [
                ("YAML_MAPPING_START_EVENT", "late_one".to_string()),
                ("YAML_ALIAS_EVENT", "late_one".to_string()),
            ]
        );
    }

    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn event_spans_never_start_earlier_than_the_last() {
        // The bound on the characters kept rests on this; every YAML fixture
        // is checked.
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "yaml" || e == "asdf") {
                    out.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut paths = Vec::new();
        walk(&root, &mut paths);
        assert!(paths.len() > 100, "{}", paths.len());
        for path in paths {
            let bytes = std::fs::read(&path).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            let mut last = 0;
            for item in Parser::new_from_str(&text) {
                let Ok((_, span)) = item else { break };
                assert!(span.start.index() >= last, "{}", path.display());
                last = span.start.index();
            }
        }
    }

    /// The anchor or alias of each event that has one, with the event's type.
    fn anchors_of(lines: &[&str]) -> Vec<(&'static str, String)> {
        events_of(lines)
            .unwrap()
            .into_iter()
            .filter_map(|e| {
                let name = match &e {
                    YamlEvent::MappingStart { anchor, .. }
                    | YamlEvent::SequenceStart { anchor, .. }
                    | YamlEvent::Scalar { anchor, .. } => anchor.clone(),
                    YamlEvent::Alias { anchor } => Some(anchor.clone()),
                    _ => None,
                };
                name.map(|n| (e.c_name(), n))
            })
            .collect()
    }

    #[test]
    fn anchors_are_named_as_written() {
        let lines = [
            "\u{feff}# A comment \u{e9}\u{fc} with & and * in it",
            "--- !<tag:x.org:top>",
            "a: &s1 plain",
            "b: &q.2 'quoted ''x'' \u{e9} &no'",
            "c: !t1 &afterTag [1, 2]",
            "d: &beforeTag !t2 {k: v}",
            "e: !<tag:x.org:y,2000:z&w> # a comment \u{fc} &no",
            "  &across",
            "  - 1",
            "f: |",
            "  block \u{e9} \u{fc}",
            "  &not_an_anchor",
            "g: &blk",
            "  k: v",
            "&kk h: [*s1, &inflow x, *inflow, !t3 &tagged_in_flow y]",
            "i: \"dq \\u00e9 & \\t\"",
            "j: &s1 redefined",
            "k: *s1",
            "l: *afterTag",
            "m: &empty",
            "n: *empty",
        ];
        let expected = [
            ("YAML_SCALAR_EVENT", "s1"),
            ("YAML_SCALAR_EVENT", "q.2"),
            ("YAML_SEQUENCE_START_EVENT", "afterTag"),
            ("YAML_MAPPING_START_EVENT", "beforeTag"),
            ("YAML_SEQUENCE_START_EVENT", "across"),
            ("YAML_MAPPING_START_EVENT", "blk"),
            ("YAML_SCALAR_EVENT", "kk"),
            ("YAML_ALIAS_EVENT", "s1"),
            ("YAML_SCALAR_EVENT", "inflow"),
            ("YAML_ALIAS_EVENT", "inflow"),
            ("YAML_SCALAR_EVENT", "tagged_in_flow"),
            ("YAML_SCALAR_EVENT", "s1"),
            ("YAML_ALIAS_EVENT", "s1"),
            ("YAML_ALIAS_EVENT", "afterTag"),
            ("YAML_SCALAR_EVENT", "empty"),
            ("YAML_ALIAS_EVENT", "empty"),
        ];
        let got = anchors_of(&lines);
        let got: Vec<(&str, &str)> = got.iter().map(|(k, n)| (*k, n.as_str())).collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn events_past_the_end_are_internal_errors() {
        let (mut source, _) = CountingSource::new(&HEADER);
        let mut reader = EventReader::new(&mut source, false);
        while reader.next().unwrap() != YamlEvent::StreamEnd {}
        assert_eq!(reader.next().unwrap_err().code(), ErrorCode::Inter);
        assert_eq!(reader.next().unwrap_err().code(), ErrorCode::Inter);
    }

    #[test]
    fn source_is_read_lazily() {
        let mut lines: Vec<&str> = HEADER.to_vec();
        // The `...` above ends the document, so a second one follows.
        lines.push("---");
        let more: Vec<String> = (0..100).map(|i| format!("k{i}: {i}")).collect();
        lines.extend(more.iter().map(String::as_str));
        let (mut source, count) = CountingSource::new(&lines);
        let mut reader = EventReader::new(&mut source, false);
        loop {
            if reader.next().unwrap() == YamlEvent::MappingEnd {
                break;
            }
        }
        let pulled = count.load(Ordering::Relaxed);
        // The document has 8 lines. The parser has looked at the next token
        // when it returns the end of the mapping, so it has taken the `---`
        // line after the document and the first line past it, 10 in all.
        assert!(pulled < 12, "pulled {pulled} lines");
    }

    #[test]
    fn source_is_asked_for_its_end_once() {
        let (mut source, _) = CountingSource::new(&HEADER);
        let calls = Arc::clone(&source.calls);
        let mut reader = EventReader::new(&mut source, false);
        while reader.next().unwrap() != YamlEvent::StreamEnd {}
        assert_eq!(calls.load(Ordering::Relaxed), HEADER.len() + 1);
        assert!(reader.next().is_err());
        assert!(reader.next().is_err());
        assert_eq!(calls.load(Ordering::Relaxed), HEADER.len() + 1);
    }

    #[test]
    fn tags_are_resolved() {
        let events =
            events_of(&["- !<tag:example.org:x> a", "- !!str b", "- ! c", "- !foo d"]).unwrap();
        let tags: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                YamlEvent::Scalar { tag, .. } => Some(tag.clone()),
                _ => None,
            })
            .collect();
        let expected: Vec<Option<String>> =
            ["tag:example.org:x", "tag:yaml.org,2002:str", "!", "!foo"]
                .iter()
                .map(|t| Some((*t).to_string()))
                .collect();
        assert_eq!(tags, expected);
    }

    #[test]
    fn empty_lines_are_dropped() {
        let events = events_of(&["a: |", "  x", "", "  y", ""]).unwrap();
        assert!(events.contains(&scalar("x\ny\n")), "{events:?}");
    }

    #[test]
    fn crlf_and_bom() {
        let expected = small_document_events();
        // FileSource strips the line ending, so lines never carry the CR.
        let with_bom: Vec<String> = HEADER
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if i == 0 {
                    format!("\u{feff}{l}")
                } else {
                    (*l).to_string()
                }
            })
            .collect();
        let refs: Vec<&str> = with_bom.iter().map(String::as_str).collect();
        assert_eq!(events_of(&refs).unwrap(), expected);

        let text: String = HEADER.iter().map(|l| format!("{l}\r\n")).collect();
        let dir = std::env::temp_dir().join(format!("yamlchan-events-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = RemoveDir(dir.clone());
        let path = dir.join("crlf.yaml");
        std::fs::write(&path, text).unwrap();
        let mut source = crate::channel::source_sink::FileSource::open(&path).unwrap();
        let mut reader = EventReader::new(&mut source, false);
        let mut events = Vec::new();
        loop {
            let event = reader.next().unwrap();
            let end = event == YamlEvent::StreamEnd;
            events.push(event);
            if end {
                break;
            }
        }
        assert_eq!(events, expected);
    }

    #[test]
    fn parse_error_is_lyaml() {
        let e = events_of(&["a: [1, 2", "b: 3"]).unwrap_err();
        assert_eq!(e.code(), ErrorCode::Lyaml);
        assert!(
            e.message()
                .starts_with("astRead(YamlChan): saphyr parse error:\n"),
            "{}",
            e.message()
        );
    }

    #[test]
    fn undefined_alias_is_lyaml() {
        let e = events_of(&["a: *nope"]).unwrap_err();
        assert_eq!(e.code(), ErrorCode::Lyaml);
    }
}

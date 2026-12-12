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

// C: yamlchan.c `AstYamlReader` (:6214) does the same for the YAML library C
// drives: one line at a time, empty lines dropped, a newline appended, and
// the end of input handed over once. `YamlEventType` (:19338) names the event
// types.

use std::vec;

use saphyr_parser::input::BufferedInput;
use saphyr_parser::{Event, Parser};

use super::Source;
use crate::error::{AstError, AstResult, ErrorCode};

/// One event of the YAML parser.
///
/// An anchor is the parser's anchor number as decimal text, so that an anchor
/// and the aliases to it compare equal.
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

/// The characters of a source, delivered one line at a time and only as the
/// parser asks for them.
struct LineChars<'a> {
    source: &'a mut dyn Source,
    verbose: bool,
    /// Whether the source has returned `None`; it is not asked again.
    ended: bool,
    /// The characters of the line being delivered, newline included.
    line: vec::IntoIter<char>,
}

impl Iterator for LineChars<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        loop {
            if let Some(c) = self.line.next() {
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

/// Reads YAML events from a line source.
pub(super) struct EventReader<'a> {
    parser: Parser<'a, BufferedInput<LineChars<'a>>>,
    /// Whether the stream has ended or failed, after which no event is left.
    done: bool,
}

impl<'a> EventReader<'a> {
    /// A reader of the events of the YAML in `source`.
    ///
    /// If `verbose` is true each line is printed to standard output as it is
    /// read from `source`.
    pub(super) fn new(source: &'a mut dyn Source, verbose: bool) -> Self {
        let chars = LineChars {
            source,
            verbose,
            ended: false,
            line: Vec::new().into_iter(),
        };
        EventReader {
            parser: Parser::new_from_iter(chars),
            done: false,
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
        let (event, _span) = match self.parser.next_event() {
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
        let event = match event {
            Event::StreamStart => YamlEvent::StreamStart,
            Event::StreamEnd => {
                self.done = true;
                YamlEvent::StreamEnd
            }
            Event::DocumentStart(_) => YamlEvent::DocumentStart,
            Event::DocumentEnd => YamlEvent::DocumentEnd,
            Event::MappingStart(anchor, tag) => YamlEvent::MappingStart {
                anchor: anchor_text(anchor),
                tag: tag.map(|t| format!("{}{}", t.handle, t.suffix)),
            },
            Event::MappingEnd => YamlEvent::MappingEnd,
            Event::SequenceStart(anchor, tag) => YamlEvent::SequenceStart {
                anchor: anchor_text(anchor),
                tag: tag.map(|t| format!("{}{}", t.handle, t.suffix)),
            },
            Event::SequenceEnd => YamlEvent::SequenceEnd,
            Event::Scalar(value, _style, anchor, tag) => YamlEvent::Scalar {
                anchor: anchor_text(anchor),
                tag: tag.map(|t| format!("{}{}", t.handle, t.suffix)),
                value: value.into_owned(),
            },
            Event::Alias(anchor) => YamlEvent::Alias {
                anchor: anchor.to_string(),
            },
            Event::Nothing => {
                self.done = true;
                return Err(AstError::new(
                    ErrorCode::Inter,
                    "astRead(YamlChan): the YAML parser returned no event.",
                ));
            }
        };
        Ok(event)
    }
}

/// The anchor of an event as text; the parser numbers anchors from 1 and uses
/// 0 for none.
fn anchor_text(id: usize) -> Option<String> {
    (id != 0).then(|| id.to_string())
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
                anchor: Some("1".to_string()),
                tag: None,
            },
            scalar("1"),
            scalar("2"),
            YamlEvent::SequenceEnd,
            scalar("b"),
            YamlEvent::Alias {
                anchor: "1".to_string(),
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

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Built-in [`Source`] and [`Sink`] implementations.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use super::{Sink, Source};

/// The text of the line `bytes` read from a file, each sequence that is not
/// UTF-8 replaced by U+FFFD.
pub(crate) fn decode_line(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

// ---------------------------------------------------------------------------
// StringSource
// ---------------------------------------------------------------------------

/// A [`Source`] that reads lines from an in-memory string.
pub struct StringSource {
    lines: Vec<String>,
    pos: usize,
}

impl StringSource {
    /// Create a new `StringSource` from the given text.
    ///
    /// The text is split on newline characters; each resulting segment
    /// becomes one line delivered by [`Source::read_line`].
    pub fn new(text: &str) -> Self {
        Self {
            lines: text.lines().map(|l| l.to_string()).collect(),
            pos: 0,
        }
    }
}

impl Source for StringSource {
    fn read_line(&mut self) -> Option<String> {
        if self.pos < self.lines.len() {
            let line = self.lines[self.pos].clone();
            self.pos += 1;
            Some(line)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// StringSink
// ---------------------------------------------------------------------------

/// A [`Sink`] that accumulates written lines into an in-memory string.
pub struct StringSink {
    buf: String,
}

impl StringSink {
    /// Create a new empty `StringSink`.
    pub fn new() -> Self {
        Self { buf: String::new() }
    }

    /// Consume the sink and return the accumulated text.
    pub fn into_string(self) -> String {
        self.buf
    }

    /// Return a reference to the accumulated text.
    pub fn as_str(&self) -> &str {
        &self.buf
    }
}

impl Default for StringSink {
    fn default() -> Self {
        Self::new()
    }
}

impl Sink for StringSink {
    fn write_line(&mut self, line: &str) {
        self.buf.push_str(line);
        self.buf.push('\n');
    }
}

// ---------------------------------------------------------------------------
// FileSource
// ---------------------------------------------------------------------------

/// A [`Source`] that reads lines from a file via buffered I/O.
///
/// Each line is the bytes up to a newline, without the newline or a
/// carriage return before it. A line that is not UTF-8 is still given, each
/// sequence that is not UTF-8 replaced by U+FFFD, so that the reader decides
/// what to make of it. The text ends at the end of the file, or at an error
/// reading it.
pub struct FileSource {
    reader: BufReader<File>,
}

impl FileSource {
    /// Open the file at `path` for reading.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        Ok(Self {
            reader: BufReader::new(file),
        })
    }
}

impl Source for FileSource {
    fn read_line(&mut self) -> Option<String> {
        let mut line = Vec::new();
        // The C library's Channels take an error reading their input as its
        // end, and `Source::read_line` has no way to report one.
        let n = self.reader.read_until(b'\n', &mut line).ok()?;
        if n == 0 {
            return None;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        Some(decode_line(line))
    }
}

// ---------------------------------------------------------------------------
// FileSink
// ---------------------------------------------------------------------------

/// A [`Sink`] that writes lines to a file via buffered I/O.
pub struct FileSink {
    writer: BufWriter<File>,
}

impl FileSink {
    /// Create (or truncate) the file at `path` for writing.
    pub fn create(path: &Path) -> io::Result<Self> {
        let file = File::create(path)?;
        Ok(Self {
            writer: BufWriter::new(file),
        })
    }
}

impl Sink for FileSink {
    fn write_line(&mut self, line: &str) {
        // Ignore write errors here; they will surface when the file is flushed.
        let _ = writeln!(self.writer, "{}", line);
    }
}

impl Drop for FileSink {
    fn drop(&mut self) {
        let _ = self.writer.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines a `FileSource` gives for a file holding `bytes`.
    fn lines_of(name: &str, bytes: &[u8]) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("file-source-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let mut source = FileSource::open(&path).unwrap();
        let lines = std::iter::from_fn(|| source.read_line()).collect();
        std::fs::remove_file(&path).unwrap();
        lines
    }

    #[test]
    fn a_line_that_is_not_utf8_is_given_with_replacement_characters() {
        assert_eq!(
            lines_of("latin1.txt", b"first\nsecond \xe9t\xe9\nthird\n"),
            ["first", "second \u{fffd}t\u{fffd}", "third"]
        );
    }

    #[test]
    fn crlf_endings_are_removed() {
        assert_eq!(
            lines_of("crlf.txt", b"a\r\nb\r\n\r\nc\rd\n"),
            ["a", "b", "", "c\rd"]
        );
    }

    #[test]
    fn a_last_line_without_a_newline_is_given() {
        assert_eq!(lines_of("last.txt", b"a\nb"), ["a", "b"]);
        assert_eq!(lines_of("lastcr.txt", b"a\nb\r"), ["a", "b\r"]);
        assert!(lines_of("empty.txt", b"").is_empty());
    }
}

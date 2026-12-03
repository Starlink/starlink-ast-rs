// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The word tokenizer that feeds the STC-S reader.
//!
//! Words are separated by white space and never span lines.
//! A word of two or more characters that ends in `(` or `)` is returned
//! without it, the parenthesis following as a word of its own, and a word
//! that starts with `(` is returned as `(` followed by the rest of the word.
//! The last [`NEWORD`] words are kept so that a message can quote the text
//! being read.

use super::super::base::ChannelBase;
use crate::error::{AstError, AstResult, ErrorCode};

/// The longest word, in bytes, that the tokenizer accepts.
pub(super) const MXWORDLEN: usize = 50;

/// The number of recent words kept to quote in messages.
pub(super) const NEWORD: usize = 10;

/// The state of the tokenizer between words.
// C: stcschan.c `WordContext`. C keeps pointers into the line buffer and
// overwrites characters with nulls; here the line is an owned string, `e` an
// index into it, and the split-off word is kept as a string of its own.
#[derive(Debug)]
pub(super) struct WordContext {
    /// The current line, or `None` before the first read and after the
    /// source is exhausted.
    line: Option<String>,
    /// The index in `line` at which scanning for the next word resumes, or
    /// `None` when the last word ran to the end of the line.
    e: Option<usize>,
    /// The remainder of a word that started with `(`, to return next.
    wnext: Option<String>,
    /// The cyclic list of the last words read.
    words: [Option<String>; NEWORD],
    /// The index in `words` at which the next word is stored.
    next: usize,
    /// Set when the reader has finished interpreting its input.
    done: bool,
    /// A `)` stripped from the end of the last word is still to be returned.
    close: bool,
    /// A `(` stripped from the end of the last word is still to be returned.
    open: bool,
}

impl WordContext {
    /// A context positioned before the first word of the source.
    // C: `GetNextWord` called with a NULL channel.
    pub(super) fn new() -> Self {
        Self {
            line: None,
            e: None,
            wnext: None,
            words: Default::default(),
            next: 0,
            done: false,
            close: false,
            open: false,
        }
    }

    /// Mark the input as fully interpreted, so that exhaustion of the source
    /// yields `None` rather than an empty word.
    pub(super) fn set_done(&mut self) {
        self.done = true;
    }

    /// The next word.
    ///
    /// `Some("")` is returned once the source is exhausted and
    /// [`set_done`](Self::set_done) has not been called, so that the word
    /// being interpreted can be completed; `None` once it has.
    // C: stcschan.c `GetNextWord`.
    pub(super) fn next_word(&mut self, base: &ChannelBase) -> AstResult<Option<String>> {
        let result: Option<String>;

        if self.open && !self.done {
            // C 1319: the "(" split from the end of the previous word.
            self.open = false;
            result = Some("(".to_string());
        } else if self.close && !self.done {
            // C 1324.
            self.close = false;
            result = Some(")".to_string());
        } else if self.wnext.is_some() && !self.done {
            // C 1335: the rest of a word that started with "(".
            result = self.wnext.take();
        } else {
            // C 1349: find the next non-white character of the current line.
            let mut start: Option<usize> = None;
            if let (Some(e), Some(line)) = (self.e, self.line.as_ref()) {
                let bytes = line.as_bytes();
                let mut p = e;
                while p < bytes.len() && is_space(bytes[p]) {
                    p += 1;
                }
                if p < bytes.len() {
                    start = Some(p);
                }
            }

            // C 1357: read lines until one is not blank.
            while start.is_none() {
                self.line = None;
                self.e = None;
                self.line = base.read_line("StcsChan");
                let Some(line) = self.line.as_ref() else {
                    break;
                };
                let bytes = line.as_bytes();
                let mut p = 0;
                while p < bytes.len() && is_space(bytes[p]) {
                    p += 1;
                }
                if p < bytes.len() {
                    start = Some(p);
                }
            }

            if let Some(s) = start {
                let line = self.line.as_ref().expect("a start implies a line");
                let bytes = line.as_bytes();

                // C 1376: find the end of the word.
                let mut end = s + 1;
                while end < bytes.len() && !is_space(bytes[end]) {
                    end += 1;
                }
                let len = end - s;
                self.e = if end < bytes.len() { Some(end) } else { None };
                let mut word = line[s..end].to_string();

                // C 1392: add the word to the cyclic list.
                self.words[self.next] = Some(word.clone());
                self.next += 1;
                if self.next == NEWORD {
                    self.next = 0;
                }

                // C 1398: words that start or end with a parenthesis.
                if len > 1 {
                    let wb = word.as_bytes();
                    if wb[len - 1] == b'(' {
                        word.truncate(len - 1);
                        self.open = true;
                    } else if wb[len - 1] == b')' {
                        word.truncate(len - 1);
                        self.close = true;
                    } else if wb[0] == b'(' {
                        self.wnext = Some(word[1..].to_string());
                        word.truncate(1);
                    }
                }
                result = Some(word);
            } else if !self.done {
                // C 1428: no more words, but the previous one is not yet
                // fully interpreted.
                result = Some(String::new());
            } else {
                result = None;
            }
        }

        // C 1434: report a word that is too long.
        if let Some(word) = &result
            && word.len() > MXWORDLEN
        {
            return Err(AstError::new(
                ErrorCode::Bgwrd,
                format!(
                    "astRead(StcsChan): Word is too long ({} characters): {}...",
                    word.len(),
                    String::from_utf8_lossy(&word.as_bytes()[..MXWORDLEN])
                ),
            ));
        }
        Ok(result)
    }

    /// The last words read, oldest first, joined by one space and cut to 50
    /// characters followed by `...` when longer.
    // C: stcschan.c `ContextFragment`.
    pub(super) fn fragment(&self) -> String {
        let mut buf = String::new();
        // `next` is where the next word will be stored, so it holds the
        // oldest word.
        let mut j = self.next;
        for _ in 0..NEWORD {
            if let Some(word) = &self.words[j] {
                buf.push_str(word);
                buf.push(' ');
            }
            j += 1;
            if j == NEWORD {
                j = 0;
            }
        }
        if buf.len() > 50 {
            let bytes = &buf.as_bytes()[..50];
            let mut cut = String::from_utf8_lossy(bytes).into_owned();
            cut.push_str("...");
            cut
        } else {
            buf.pop();
            buf
        }
    }
}

/// C's `isspace` for the bytes of a line.
pub(super) fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        let base = ChannelBase::with_string_source(text);
        let mut con = WordContext::new();
        let mut out = Vec::new();
        loop {
            let w = con.next_word(&base).unwrap().unwrap();
            if w.is_empty() {
                return out;
            }
            out.push(w);
        }
    }

    #[test]
    fn word_stream_crosses_lines_without_joining() {
        assert_eq!(
            words("Circle ICRS\n 10 20\n1"),
            ["Circle", "ICRS", "10", "20", "1"]
        );
    }

    #[test]
    fn parentheses_split_from_words_of_two_or_more_characters() {
        assert_eq!(
            words("Union ICRS (Circle 1 2 3) ( Not (Circle 4 5 6) )"),
            [
                "Union", "ICRS", "(", "Circle", "1", "2", "3", ")", "(", "Not", "(", "Circle", "4",
                "5", "6", ")", ")"
            ]
        );
    }

    #[test]
    fn lone_closing_parenthesis_is_returned_unchanged() {
        assert_eq!(words("Circle 1 ) 2"), ["Circle", "1", ")", "2"]);
    }

    #[test]
    fn fragment_quotes_a_split_word_unsplit() {
        let base = ChannelBase::with_string_source("Union (Circle 1");
        let mut con = WordContext::new();
        assert_eq!(con.next_word(&base).unwrap().as_deref(), Some("Union"));
        assert_eq!(con.next_word(&base).unwrap().as_deref(), Some("("));
        assert_eq!(con.fragment(), "Union (Circle");
        assert_eq!(con.next_word(&base).unwrap().as_deref(), Some("Circle"));
        assert_eq!(con.fragment(), "Union (Circle");
    }

    #[test]
    fn over_long_word_is_ast_bgwrd() {
        let long = "a".repeat(51);
        let base = ChannelBase::with_string_source(&long);
        let mut con = WordContext::new();
        let err = con.next_word(&base).unwrap_err();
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
    fn blank_lines_are_skipped() {
        assert_eq!(words("Circle\n\n   \nICRS"), ["Circle", "ICRS"]);
    }

    #[test]
    fn exhausted_source_yields_empty_until_done() {
        let base = ChannelBase::with_string_source("Circle");
        let mut con = WordContext::new();
        assert_eq!(con.next_word(&base).unwrap().as_deref(), Some("Circle"));
        assert_eq!(con.next_word(&base).unwrap().as_deref(), Some(""));
        assert_eq!(con.next_word(&base).unwrap().as_deref(), Some(""));
        con.set_done();
        assert_eq!(con.next_word(&base).unwrap(), None);
    }

    #[test]
    fn fragment_quotes_the_last_words() {
        let base = ChannelBase::with_string_source("Circle ICRS 10 20 1");
        let mut con = WordContext::new();
        assert_eq!(con.fragment(), "");
        for _ in 0..5 {
            con.next_word(&base).unwrap();
        }
        assert_eq!(con.fragment(), "Circle ICRS 10 20 1");

        let text = "w01 w02 w03 w04 w05 w06 w07 w08 w09 w10 w11 w12";
        let base = ChannelBase::with_string_source(text);
        let mut con = WordContext::new();
        for _ in 0..12 {
            con.next_word(&base).unwrap();
        }
        // w01 and w02 are gone: 10 words of 3 characters and spaces is 40.
        assert_eq!(con.fragment(), "w03 w04 w05 w06 w07 w08 w09 w10 w11 w12");

        let text = "aaaaaaaa bbbbbbbb cccccccc dddddddd eeeeeeee ffffffff gggggggg hhhhhhhh iiiiiiii jjjjjjjj kkkkkkkk llllllll";
        let base = ChannelBase::with_string_source(text);
        let mut con = WordContext::new();
        for _ in 0..12 {
            con.next_word(&base).unwrap();
        }
        assert_eq!(
            con.fragment(),
            "cccccccc dddddddd eeeeeeee ffffffff gggggggg hhhhhhhh iiiiiiii jjjjjjjj kkkkkkkk llllllll"
                [..50]
                .to_string()
                + "..."
        );
    }

    #[test]
    fn fragment_of_exactly_fifty_bytes_is_not_cut() {
        // Five words of nine characters, each followed by a space, fill the
        // buffer to exactly 50 bytes.
        let text = "aaaaaaaaa bbbbbbbbb ccccccccc ddddddddd eeeeeeeee";
        let base = ChannelBase::with_string_source(text);
        let mut con = WordContext::new();
        for _ in 0..5 {
            con.next_word(&base).unwrap();
        }
        assert_eq!(con.fragment(), text);

        // One more character makes 51, which is cut.
        let text = "aaaaaaaaa bbbbbbbbb ccccccccc ddddddddd eeeeeeeeee";
        let base = ChannelBase::with_string_source(text);
        let mut con = WordContext::new();
        for _ in 0..5 {
            con.next_word(&base).unwrap();
        }
        assert_eq!(con.fragment(), text[..50].to_string() + "...");
    }
}

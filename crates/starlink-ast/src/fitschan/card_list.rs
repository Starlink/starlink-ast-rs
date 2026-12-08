// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Ordered collection of FITS header cards with position tracking.

use std::cell::RefCell;

use super::card::{Consumption, FitsCard, FitsValue, bad_value_warning, check_fits_name};
use super::fits_match::{match_keyword, match_keyword_checked};
use crate::error::{AstError, AstResult, ErrorCode};

/// An ordered collection of [`FitsCard`]s with position-based iteration.
///
/// A CardList has a current position, which identifies the current card and
/// advances as cards are found and stored, as a
/// [`FitsChan`](super::FitsChan)'s [Card](super::FitsChan::card) attribute
/// does.
#[derive(Debug, Clone)]
pub struct CardList {
    cards: Vec<FitsCard>,
    position: usize,
    /// Keyword names read with `mark=1` during the current read pass. Filled
    /// by the `*_marked` getters and `record_consumed`, drained by
    /// `take_consumed_names`. Interior mutability lets the `&self` readers
    /// record consumption without taking `&mut self`. Mirrors the C
    /// `MarkCard` side effect of `GetValue(..., mark=1, ...)`.
    consumed_names: RefCell<Vec<String>>,
    /// The keywords [`set_float`](Self::set_float) and
    /// [`set_string`](Self::set_string) have written since
    /// [`record_writes`](Self::record_writes), or `None` when not recording.
    /// `SpecTrans` writes its translations through these, so on its list
    /// they are the keywords C's separate translations FitsChan holds.
    written_names: RefCell<Option<Vec<String>>>,
    /// Whether cards added from now on should be stamped as "new" so that
    /// [`fix_new`](CardList::fix_new) can strip them again. Mirrors C's
    /// `mark_new` thread-global (fitschan.c:40758).
    mark_new: bool,
    /// Copies of the cards a write replaced while marking cards new, most
    /// recent last, so that abandoning the axis descriptions being written
    /// can put them back. C's `replaced_cards` list (`SaveReplaced`).
    replaced: Vec<ReplacedCard>,
}

/// A card a write replaced, and which of the new-card flags its
/// replacement still carries (C's `ReplacedCard`).
#[derive(Debug, Clone)]
struct ReplacedCard {
    card: FitsCard,
    pending_write: bool,
    pending_version: bool,
}

/// Which of C's two "new card" flags a [`fix_new`](CardList::fix_new) call
/// acts on (fitschan.c:1652-1653).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NewScope {
    /// C's `NEW1`: cards added anywhere in the current `astWrite` call.
    Write,
    /// C's `NEW2`: cards added during the current per-version pass.
    Version,
}

/// A value card's comment as C's `NewCard` stores it: without its leading
/// and trailing white space, and none if nothing is left. White space is
/// Unicode's, which includes every character C's `isspace` accepts.
pub(crate) fn card_comment(comment: &str) -> Option<String> {
    let comment = comment.trim();
    (!comment.is_empty()).then(|| comment.to_string())
}

impl CardList {
    /// Create an empty card list.
    pub fn new() -> Self {
        Self {
            cards: Vec::new(),
            position: 0,
            consumed_names: RefCell::new(Vec::new()),
            written_names: RefCell::new(None),
            mark_new: false,
            replaced: Vec::new(),
        }
    }

    /// Return the number of cards in the list.
    pub fn len(&self) -> usize {
        self.cards.len()
    }

    /// Return true if the list contains no cards.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    /// A list of copies of the cards in `range`, leaving out consumed ones.
    pub(crate) fn sub_list(&self, range: std::ops::RangeInclusive<usize>) -> CardList {
        let mut list = CardList::new();
        for card in &self.cards[range] {
            if !card.is_consumed() {
                list.cards.push(card.clone());
            }
        }
        list
    }

    /// Append a card at the end of the list.
    pub fn push(&mut self, card: FitsCard) {
        self.cards.push(card);
    }

    /// Insert a block of cards in front of the current card, preserving
    /// their order, and leave that card current. Used by the NATIVE writer,
    /// whose cards C stores one at a time with `InsCard`, so they are
    /// flagged new as [`ins_card`](Self::ins_card) flags them.
    pub(crate) fn insert_at_current(&mut self, mut block: Vec<FitsCard>) {
        if self.mark_new {
            for card in &mut block {
                card.flags.new_write = true;
                card.flags.new_version = true;
            }
        }
        let n = block.len();
        let at = self.position.min(self.cards.len());
        self.cards.splice(at..at, block);
        self.position = at + n;
    }

    /// Insert a block of `ASTWARN` comment cards holding `text` in front of the
    /// current card, mirroring the card sequence C `Warn` (fitschan.c:35184)
    /// writes: a leading blank `ASTWARN`, one card per wrapped ~60-character
    /// line of the text, then a trailing blank `ASTWARN`. Each card is stored
    /// as a string-valued `ASTWARN` keyword so the header writer renders
    /// `ASTWARN = '...'`.
    ///
    /// C writes every card with `astSetFitsS( ..., overwrite = 0 )`, which
    /// `InsCard` (fitschan.c:16022) inserts before the current card and leaves
    /// that card current — so the position advances past the block and
    /// consecutive warnings chain in front of the same card.
    ///
    /// The block is *not* added if an identical block of adjacent `ASTWARN`
    /// cards already exists (fitschan.c:35189-35247).
    pub(crate) fn push_astwarn(&mut self, text: &str) {
        let lines = super::card::wrap_warning_text(text);
        if lines.is_empty() || self.astwarn_block_exists(&lines) {
            return;
        }

        // During a write, the cards are flagged new like any other the write
        // adds, so that a failed write removes them.
        let mark_new = self.mark_new;
        let astwarn = |s: &str| {
            let mut flags = crate::fitschan::card::CardFlags::default();
            if mark_new {
                flags.new_write = true;
                flags.new_version = true;
            }
            FitsCard {
                keyword: "ASTWARN".to_string(),
                value: FitsValue::String(s.to_string()),
                comment: None,
                flags,
            }
        };

        let mut block = Vec::with_capacity(lines.len() + 2);
        block.push(astwarn(" "));
        for line in &lines {
            block.push(astwarn(line));
        }
        block.push(astwarn(" "));

        let n = block.len();
        let at = self.position.min(self.cards.len());
        self.cards.splice(at..at, block);
        // The card that was current stays current; it has moved down by `n`.
        self.position = at + n;
    }

    /// True when the list already holds `lines` as a run of adjacent `ASTWARN`
    /// cards. Mirrors C `Warn`'s dedup probe (fitschan.c:35189-35247): search
    /// the whole list for the first line, then require each later line on the
    /// next card. A partial match is not a match. Leaves the current position
    /// unchanged, as C does by reinstating the saved card index
    /// (fitschan.c:35249).
    fn astwarn_block_exists(&self, lines: &[String]) -> bool {
        let is_astwarn_holding = |card: &FitsCard, want: &str| {
            card.keyword.eq_ignore_ascii_case("ASTWARN")
                && matches!(&card.value, FitsValue::String(s) if s == want)
        };
        let first = &lines[0];
        for start in 0..self.cards.len() {
            if !is_astwarn_holding(&self.cards[start], first) {
                continue;
            }
            let all_present = lines[1..].iter().enumerate().all(|(k, line)| {
                self.cards
                    .get(start + 1 + k)
                    .is_some_and(|c| is_astwarn_holding(c, line))
            });
            if all_present {
                return true;
            }
        }
        false
    }

    /// Store a card as [`FitsChan::put_fits`](super::FitsChan::put_fits)
    /// stores one, then make the card after it current.
    ///
    /// Without `overwrite`, the card is inserted in front of the current
    /// card.
    /// With `overwrite`, it replaces the current card, whatever that card's
    /// keyword, and a card with no comment takes the comment of the card it
    /// replaces.
    /// At end-of-file, either way, the card is appended.
    ///
    /// In both cases the position is left identifying the card *after* the one
    /// stored, so a run of stores appends in call order, as
    /// [`FitsChan::put_fits`](super::FitsChan::put_fits) and the
    /// [`FitsChan`](super::FitsChan) `set_fits_*` methods leave the Card
    /// attribute.
    // C: the astPutFits / astSetFits<X> contract, "In either case, the Card
    // attribute is then incremented by one so that it subsequently identifies
    // the card following the one stored" (fitschan.c:25613); the comment is
    // kept as `SetValue` keeps it.
    pub fn put(&mut self, mut card: FitsCard, overwrite: bool) {
        if overwrite && card.comment.as_deref().is_none_or(|c| c.trim().is_empty()) {
            card.comment = self
                .current()
                .and_then(|c| c.c_comment())
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty());
        }
        self.ins_card(card, overwrite);
    }

    /// Find the first card matching the given keyword (case-insensitive),
    /// passing over cards a read has consumed.
    // C: consumed cards are passed over as fitschan.c `MoveCard` does.
    pub fn find(&self, keyword: &str) -> Option<&FitsCard> {
        self.cards
            .iter()
            .find(|c| !c.is_consumed() && c.keyword.eq_ignore_ascii_case(keyword))
    }

    /// Search forward from the current position for a card matching keyword.
    ///
    /// If found, advances position past the result and returns a reference.
    /// If not found, position is unchanged.
    pub fn find_next(&mut self, keyword: &str) -> Option<&FitsCard> {
        let start = self.position;
        for i in start..self.cards.len() {
            if self.cards[i].keyword.eq_ignore_ascii_case(keyword) {
                self.position = i + 1;
                return Some(&self.cards[i]);
            }
        }
        None
    }

    /// Like [`Self::find_next`], but skips cards consumed by a read.
    ///
    /// [`Self::find_next`] still sees consumed cards.
    // C: `CARDUSED` / `ignore_used` in the public card-search path.
    pub fn find_next_visible(&mut self, keyword: &str) -> Option<&FitsCard> {
        let start = self.position;
        for i in start..self.cards.len() {
            if !self.cards[i].is_consumed() && self.cards[i].keyword.eq_ignore_ascii_case(keyword) {
                self.position = i + 1;
                return Some(&self.cards[i]);
            }
        }
        None
    }

    /// Get the integer value of the first card matching keyword.
    pub fn get_int(&self, keyword: &str) -> Option<i64> {
        self.find(keyword).and_then(|c| match &c.value {
            FitsValue::Int(v) | FitsValue::KInt(v) => Some(*v),
            FitsValue::Float(v) => Some(*v as i64),
            _ => None,
        })
    }

    /// The floating-point value of the first card named `keyword`, as C's
    /// `astGetFitsF` gives it to the reader: `None` when there is no such
    /// card, and C's errors when its value does not convert.
    // C: fitschan.c `GetFits<X>` with `CnvValue`.
    pub(crate) fn get_fits_float(&self, keyword: &str) -> AstResult<Option<f64>> {
        let Some(card) = self.find(keyword) else {
            return Ok(None);
        };
        let context = |e: AstError| {
            AstError::new(
                e.code(),
                format!(
                    "{}\nastGetFitsF(FitsChan): Cannot get value for FITS keyword '{keyword}'.",
                    e.message()
                ),
            )
        };
        match super::card_value::cnv_type(
            Some(&card.value),
            super::card_value::Want::Float,
            0,
            card.c_name(),
        )
        .map_err(context)?
        {
            Some(super::card_value::Got::Float(v)) => Ok(Some(v)),
            _ => Err(context(AstError::new(
                ErrorCode::Ftcnv,
                format!(
                    "astGetFitsF(FitsChan): Cannot convert FITS keyword '{}' to floating point.",
                    card.c_name()
                ),
            ))),
        }
    }

    /// Get the floating-point value of the first card matching keyword,
    /// converted as [`FitsChan::get_fits_f`](super::FitsChan::get_fits_f)
    /// converts it, so that a logical, the real part of a complex value and a
    /// string holding a number are accepted.
    /// `None` when there is no such card or its value does not convert.
    // C: fitschan.c `CnvType`.
    pub fn get_float(&self, keyword: &str) -> Option<f64> {
        let card = self.find(keyword)?;
        match super::card_value::cnv_type(
            Some(&card.value),
            super::card_value::Want::Float,
            0,
            &card.keyword,
        ) {
            Ok(Some(super::card_value::Got::Float(v))) => Some(v),
            _ => None,
        }
    }

    /// Get the string value of the first card matching keyword.
    pub fn get_string(&self, keyword: &str) -> Option<String> {
        self.find(keyword).and_then(|c| match &c.value {
            FitsValue::String(s) => Some(s.clone()),
            _ => None,
        })
    }

    /// Get the logical value of the first card matching keyword.
    pub fn get_logical(&self, keyword: &str) -> Option<bool> {
        self.find(keyword).and_then(|c| match &c.value {
            FitsValue::Logical(v) => Some(*v),
            _ => None,
        })
    }

    // -----------------------------------------------------------------------
    // Read-consumption tracking (C "USED card" mechanism)
    //
    // The `*_marked` getters mirror C `GetValue(..., mark=1, ...)`: a value
    // read this way records its keyword so the originating card can later be
    // flagged consumed (excluded from output). The plain getters above are
    // the `mark=0` analogues — used for observation-detail keywords that must
    // survive into the output even though they were read.
    // -----------------------------------------------------------------------

    /// Record a keyword as consumed by the current read pass.
    pub(crate) fn record_consumed(&self, keyword: &str) {
        self.consumed_names.borrow_mut().push(keyword.to_string());
    }

    /// `get_float`, recording the keyword as consumed when a card is found.
    pub(crate) fn get_float_marked(&self, keyword: &str) -> Option<f64> {
        let v = self.get_float(keyword);
        if v.is_some() {
            self.record_consumed(keyword);
        }
        v
    }

    /// `get_string`, recording the keyword as consumed when a card is found.
    pub(crate) fn get_string_marked(&self, keyword: &str) -> Option<String> {
        let v = self.get_string(keyword);
        if v.is_some() {
            self.record_consumed(keyword);
        }
        v
    }

    /// Apply the unconditional trailing-space strip that C's FITS-WCS
    /// ingestion path (`WcsFcRead`) applies to every recognized string
    /// keyword immediately before storing it into the `FitsStore`
    /// (fitschan.c:37035):
    ///
    /// ```c
    /// if( CnvValue( fc, AST__STRING, undef, &cval, method, status ) ) {
    ///    cval[ astChrLen( cval ) ] = 0;  /* Exclude trailing spaces */
    ///    SetItemC( (char *****) item, i, jm, s, cval, status );
    /// ```
    ///
    /// This has no length gate, unlike the generic-accessor `<= 8` char
    /// rule (`card.rs::parse_string_value`, mirroring `MAKE_FGET`/
    /// `astGetFits<X>`, fitschan.c ~15407-15420): C keeps the two rules
    /// distinct, so a long padded value read through `astGetFitsS` keeps
    /// its padding, while the same value read into the `FitsStore` by
    /// `WcsFcRead` does not. This applies regardless of the keyword's
    /// `mark` flag — `mark` only gates whether the source card is later
    /// flagged consumed, not whether the stored value gets stripped
    /// (e.g. TIMESYS is `mark=0` at fitschan.c:36945-36952 but still
    /// goes through this same strip).
    ///
    /// Callers apply this at WCS-store call sites only
    /// (`wcs_keywords.rs`, `enc_aips.rs`, `enc_class.rs`) — never at
    /// plain `get_string`/`get_string_marked` sites used for other
    /// purposes, such as `SpecTrans`'s own CTYPE condition checks
    /// (which mirror C's `GetValue2`, which does no stripping at all).
    pub(crate) fn strip_wcs_store_string(value: Option<String>) -> Option<String> {
        // Mirrors C `ChrLen` (fitschan.c:6381-6440), which scans back
        // from the end and stops at the first character that is both
        // printable and not whitespace (`isprint(c) && !isspace(c)`) —
        // equivalent to the first ASCII graphic character (space is
        // printable but is whitespace, so it does not stop the scan).
        value.map(|s| {
            s.trim_end_matches(|c: char| !c.is_ascii_graphic())
                .to_string()
        })
    }

    /// `find`, recording the keyword as consumed when a card is found.
    #[allow(dead_code)]
    pub(crate) fn find_marked(&self, keyword: &str) -> Option<&FitsCard> {
        let found = self.find(keyword);
        if found.is_some() {
            self.record_consumed(keyword);
        }
        found
    }

    /// Start recording the keywords written by `set_float` and `set_string`.
    pub(crate) fn record_writes(&self) {
        *self.written_names.borrow_mut() = Some(Vec::new());
    }

    /// The keywords written since [`record_writes`](Self::record_writes),
    /// which stops recording.
    pub(crate) fn take_written_names(&self) -> Vec<String> {
        self.written_names.borrow_mut().take().unwrap_or_default()
    }

    fn note_written(&self, keyword: &str) {
        if let Some(names) = self.written_names.borrow_mut().as_mut() {
            names.push(keyword.to_ascii_uppercase());
        }
    }

    /// Drain and return the keyword names recorded as consumed this pass.
    pub(crate) fn take_consumed_names(&self) -> Vec<String> {
        std::mem::take(&mut self.consumed_names.borrow_mut())
    }

    /// Mark the first non-`Used`, non-protected card matching `keyword` as
    /// `Provisional`, mirroring C `MarkCard` (fitschan.c:23098). A no-op when
    /// no matching card exists — so SpecTrans-synthesized keywords (which have
    /// no card in this list) are silently ignored, while genuine originals are
    /// marked.
    pub(crate) fn mark_card(&mut self, keyword: &str) {
        if let Some(card) = self.cards.iter_mut().find(|c| {
            c.keyword.eq_ignore_ascii_case(keyword)
                && c.flags.consumption != Consumption::Used
                && !c.flags.protected
        }) {
            card.flags.consumption = Consumption::Provisional;
        }
    }

    /// Mark *every* non-`Used`, non-protected card matching `keyword` as
    /// `Provisional`, mirroring C `MarkAllCards` (fitschan.c:23216).
    ///
    /// This is the consumption rule for the `GetValue2` path that `SpecTrans`
    /// and `ClassTrans` read through. The value a translation uses is still
    /// the first match, but a header that concatenates several HDUs' worth of
    /// WCS cards under one keyword must not keep its later copies: leaving
    /// them behind produces a partial, self-inconsistent WCS description.
    pub(crate) fn mark_all_cards(&mut self, keyword: &str) {
        for card in self.cards.iter_mut() {
            if card.keyword.eq_ignore_ascii_case(keyword)
                && card.flags.consumption != Consumption::Used
                && !card.flags.protected
            {
                card.flags.consumption = Consumption::Provisional;
            }
        }
    }

    /// Mark the card at `index` as provisionally consumed, mirroring C
    /// `MarkCard` (fitschan.c:23123): a card carrying the `PROTECTED` flag is
    /// exempt, and a card already `Used` is left alone.
    pub(crate) fn mark_at(&mut self, index: usize) {
        if let Some(card) = self.cards.get_mut(index)
            && !card.flags.protected
            && card.flags.consumption != Consumption::Used
        {
            card.flags.consumption = Consumption::Provisional;
        }
    }

    /// Validate and mark the AST banner comment block adjacent to the card at
    /// `index`, mirroring C `ComBlock` (fitschan.c:7972). `incr` is `-1` to
    /// scan backwards from the card before `index` (delimiter character `+`)
    /// and `1` to scan forwards from the card after it (delimiter `-`).
    ///
    /// A block is complete when every card in it is a COMMENT whose text
    /// starts and ends with `AST`, terminated by a card whose interior is
    /// nothing but the delimiter character and spaces. Nothing is marked
    /// unless the whole block validates.
    pub(crate) fn mark_com_block(&mut self, index: usize, incr: i32) -> bool {
        let del = if incr == 1 { '-' } else { '+' };
        let mut found = Vec::new();
        let mut i = index as isize;
        loop {
            i += incr as isize;
            if i < 0 || i as usize >= self.cards.len() {
                return false;
            }
            let FitsValue::Comment(text) = &self.cards[i as usize].value else {
                return false;
            };
            let t = text.trim_end();
            if t.len() < 6 || !t.starts_with("AST") || !t.ends_with("AST") {
                return false;
            }
            found.push(i as usize);
            if t[3..t.len() - 3].chars().all(|c| c == del || c == ' ') {
                break;
            }
        }
        for idx in found {
            self.mark_at(idx);
        }
        true
    }

    /// Make every card available again, as C's `FixUsed` with `reset` does
    /// (fitschan.c:16668): no card is consumed or provisionally consumed.
    pub(crate) fn reset_used(&mut self) {
        for card in self.cards.iter_mut() {
            card.flags.consumption = Consumption::Free;
        }
    }

    /// Resolve provisional consumption after a read completes, mirroring C
    /// `FixUsed` (fitschan.c:16488). On success (`promote`) provisional cards
    /// become `Used`; otherwise they revert to `Free`. When `remove` is set
    /// (NATIVE-encoding read), consumed cards are physically deleted instead.
    pub(crate) fn fix_used(&mut self, promote: bool, remove: bool) {
        if remove {
            // A removed current card passes currency to the next card kept,
            // as C's `DeleteCard` does.
            let before = self.cards[..self.position.min(self.cards.len())]
                .iter()
                .filter(|c| c.flags.consumption != Consumption::Provisional)
                .count();
            self.cards
                .retain(|c| c.flags.consumption != Consumption::Provisional);
            self.position = before;
        } else {
            let target = if promote {
                Consumption::Used
            } else {
                Consumption::Free
            };
            for c in &mut self.cards {
                if c.flags.consumption == Consumption::Provisional {
                    c.flags.consumption = target;
                }
            }
        }
        self.position = self.position.min(self.cards.len());
    }

    /// Mark the first card matching `keyword` as protected, exempting it from
    /// consumption marking. Foundation for the public `astRetainFits`.
    /// Returns `true` when a card was found.
    #[allow(dead_code)]
    pub(crate) fn set_protected(&mut self, keyword: &str) -> bool {
        if let Some(card) = self
            .cards
            .iter_mut()
            .find(|c| c.keyword.eq_ignore_ascii_case(keyword))
        {
            card.flags.protected = true;
            true
        } else {
            false
        }
    }

    /// Record `keyword` as consumed, then delete the first card matching it.
    ///
    /// Used by SpecTrans when it translates a non-standard original keyword
    /// into a canonical form: the original is removed from the working `trans`
    /// list and recorded so it is later marked consumed on the source FitsChan
    /// (and thus excluded from output), mirroring C `SpecTrans`'s `MarkCard`
    /// on each translated original.
    pub(crate) fn delete_consumed(&mut self, keyword: &str) -> bool {
        self.record_consumed(keyword);
        self.delete(keyword)
    }

    /// Delete the first card matching keyword. Returns true if a card was deleted.
    pub fn delete(&mut self, keyword: &str) -> bool {
        if let Some(idx) = self
            .cards
            .iter()
            .position(|c| c.keyword.eq_ignore_ascii_case(keyword))
        {
            self.cards.remove(idx);
            // Adjust position if needed.
            if self.position > idx && self.position > 0 {
                self.position -= 1;
            }
            true
        } else {
            false
        }
    }

    /// Delete the card at the current position.
    ///
    /// If the position is past the end, this is a no-op.
    pub fn delete_at_position(&mut self) {
        if self.position < self.cards.len() {
            self.cards.remove(self.position);
        }
    }

    /// Reset the position to the beginning of the list.
    pub fn rewind(&mut self) {
        self.position = 0;
    }

    /// Set the current position, clamped to end-of-file.
    ///
    /// Passing `usize::MAX` is the idiom for "end of file".
    // C: as `astSetCard( this, INT_MAX )`.
    pub fn set_position(&mut self, pos: usize) {
        self.position = pos.min(self.cards.len());
    }

    /// The keyword of the card at `index` and how many cards with that
    /// keyword precede it, by which [`occurrence_index`](Self::occurrence_index)
    /// finds it again after cards are added or removed elsewhere; `None` at
    /// end-of-file.
    pub(crate) fn card_occurrence(&self, index: usize) -> Option<(String, usize)> {
        let keyword = self.cards.get(index)?.keyword.clone();
        let n = self.cards[..index]
            .iter()
            .filter(|c| c.keyword == keyword)
            .count();
        Some((keyword, n))
    }

    /// The index of the card with `keyword` preceded by `n` others with it.
    pub(crate) fn occurrence_index(&self, keyword: &str, n: usize) -> Option<usize> {
        self.cards
            .iter()
            .enumerate()
            .filter(|(_, c)| c.keyword == keyword)
            .nth(n)
            .map(|(i, _)| i)
    }

    /// Return the current position.
    pub fn position(&self) -> usize {
        self.position
    }

    /// Begin marking every subsequently added card as "new", mirroring C's
    /// `mark_new = 1` at the head of `Write` (fitschan.c:40758). While set,
    /// [`put_or_append`] stamps both the `NEW1` and `NEW2` equivalents onto
    /// each card it inserts, so [`fix_new`] can later strip them.
    pub(crate) fn begin_marking_new(&mut self) {
        self.mark_new = true;
    }

    /// Stop marking added cards as "new", mirroring C's `mark_new = 0` at
    /// the tail of `Write` (fitschan.c:40887).
    pub(crate) fn end_marking_new(&mut self) {
        self.mark_new = false;
    }

    /// Resolve the cards flagged "new" by the current write pass, mirroring
    /// C `FixNew` (fitschan.c:16472).
    ///
    /// When `remove` is set the flagged cards are deleted outright, which is
    /// how C discards the partial description a failed version emitted;
    /// otherwise the flag alone is cleared and the cards are kept. The scope
    /// selects which of C's two flags to act on: [`NewScope::Write`] is
    /// `NEW1` (the whole `astWrite` call) and [`NewScope::Version`] is `NEW2`
    /// (one pass of the per-version loop).
    ///
    /// As in C, when any card is removed the position is left at
    /// end-of-file; when none is, the original position is retained.
    pub(crate) fn fix_new(&mut self, scope: NewScope, remove: bool) {
        // Each flagged card that replaced an earlier one is changed back
        // into it first when the flagged cards are to go, so it is kept.
        self.fix_replaced(scope == NewScope::Write, scope == NewScope::Version, remove);
        let get = |f: &crate::fitschan::card::CardFlags| match scope {
            NewScope::Write => f.new_write,
            NewScope::Version => f.new_version,
        };
        if remove {
            let before = self.cards.len();
            self.cards.retain(|c| !get(&c.flags));
            if self.cards.len() != before {
                self.position = self.cards.len();
                return;
            }
        } else {
            for c in &mut self.cards {
                match scope {
                    NewScope::Write => c.flags.new_write = false,
                    NewScope::Version => c.flags.new_version = false,
                }
            }
        }
        self.position = self.position.min(self.cards.len());
    }

    /// C's `FixReplaced`: deal with the cards replaced by cards that carry
    /// the `write` (NEW1) or `version` (NEW2) flag, most recent first. With
    /// `restore` the replacement, the first card for the keyword that carries
    /// the flag, is changed back into the card it replaced; if no card holds
    /// the keyword any more, the card is appended at the end. Without it the
    /// replacement is only noted as no longer carrying the flag. A copy whose
    /// replacement carries neither flag is forgotten. The current card is
    /// left as it was.
    pub(crate) fn fix_replaced(&mut self, write: bool, version: bool, restore: bool) {
        let at_end = self.position >= self.cards.len();
        let mut i = self.replaced.len();
        while i > 0 {
            i -= 1;
            let rep = &mut self.replaced[i];
            let hit = (write && rep.pending_write) || (version && rep.pending_version);
            if !hit {
                continue;
            }
            if !restore {
                if write {
                    rep.pending_write = false;
                }
                if version {
                    rep.pending_version = false;
                }
            } else {
                let keyword = rep.card.keyword.clone();
                let flagged =
                    |c: &FitsCard| (write && c.flags.new_write) || (version && c.flags.new_version);
                let mut nkey = 0;
                let mut newcard = None;
                for (k, c) in self.cards.iter().enumerate() {
                    if c.keyword == keyword {
                        nkey += 1;
                        if flagged(c) {
                            newcard = Some(k);
                            break;
                        }
                    }
                }
                let rep = &mut self.replaced[i];
                if newcard.is_none() && nkey == 0 {
                    self.cards.push(rep.card.clone());
                } else if let Some(k) = newcard {
                    self.cards[k] = rep.card.clone();
                }
                rep.pending_write = false;
                rep.pending_version = false;
            }
            if !self.replaced[i].pending_write && !self.replaced[i].pending_version {
                self.replaced.remove(i);
            }
        }
        if at_end {
            self.position = self.cards.len();
        }
    }

    // -----------------------------------------------------------------------
    // The current card, as C's FitsChan models it
    //
    // C keeps a pointer to the current card, or NULL at end-of-file, and its
    // public functions skip cards a read has consumed (`CARDUSED` with the
    // default `ignore_used` of 1). Here the current card is `position`, an
    // index into `cards`, which still holds the consumed cards; `len()` is
    // end-of-file.
    // -----------------------------------------------------------------------

    /// Whether card `i` is skipped by the public card functions.
    fn hidden(&self, i: usize) -> bool {
        self.cards[i].is_consumed()
    }

    /// The current card, or `None` at end-of-file.
    pub(crate) fn current(&self) -> Option<&FitsCard> {
        self.cards.get(self.position)
    }

    /// C's `MoveCard`: move `mv` cards towards end-of-file (or, if negative,
    /// towards the first card), counting only cards not consumed. Returns the
    /// number of cards moved.
    pub(crate) fn move_card(&mut self, mv: i64) -> i64 {
        if self.cards.is_empty() || mv == 0 {
            return 0;
        }
        let n = self.cards.len();
        let mut card = self.position;
        let mut moved = 0;
        if mv > 0 {
            while moved < mv && card < n {
                card += 1;
                if card < n && !self.hidden(card) {
                    moved += 1;
                }
            }
        } else if card != 0 {
            // From end-of-file the first step back reaches the last card.
            while moved < -mv {
                let mut card0 = card;
                loop {
                    card0 -= 1;
                    if card0 == 0 || !self.hidden(card0) {
                        break;
                    }
                }
                if self.hidden(card0) {
                    break;
                }
                card = card0;
                moved += 1;
                if card == 0 {
                    break;
                }
            }
        }
        self.position = card;
        moved
    }

    /// C's `ClearCard`: make the first card not consumed the current card.
    pub(crate) fn clear_card(&mut self) {
        if self.cards.is_empty() {
            return;
        }
        self.position = 0;
        if self.hidden(0) {
            self.move_card(1);
        }
    }

    /// C's `GetCard`: the 1-based index of the current card among the cards
    /// not consumed, one more than their number at end-of-file, and 0 for an
    /// empty list.
    pub(crate) fn get_card(&mut self) -> usize {
        if self.cards.is_empty() {
            return 0;
        }
        let card0 = self.position;
        self.clear_card();
        let mut index = 1;
        while self.position != card0 && self.position < self.cards.len() {
            index += 1;
            self.move_card(1);
        }
        index
    }

    /// C's `SetCard`: rewind, then move forward `icard - 1` cards.
    pub(crate) fn set_card(&mut self, icard: i64) {
        self.clear_card();
        self.move_card(icard.saturating_sub(1));
    }

    /// C's `TestCard`: whether the current card is not the first.
    pub(crate) fn test_card(&mut self) -> bool {
        let card = self.get_card();
        self.clear_card();
        if self.get_card() == card {
            false
        } else {
            self.set_card(card as i64);
            true
        }
    }

    /// C's `GetNcard`: the number of cards not consumed.
    pub(crate) fn ncard(&self) -> usize {
        self.cards.iter().filter(|c| !c.is_consumed()).count()
    }

    /// C's `GetNkey`: the number of different keywords among the cards not
    /// consumed.
    pub(crate) fn nkey(&self) -> usize {
        let names: std::collections::HashSet<&str> = self
            .cards
            .iter()
            .filter(|c| !c.is_consumed())
            .map(|c| c.c_name())
            .collect();
        names.len()
    }

    /// C's `KeyFields`: the number of cards not consumed whose keyword
    /// matches `template` (see [`match_keyword`]), and the lowest and highest
    /// value of each of the first `maxfld` integer (`%d`) fields among them.
    pub(crate) fn key_fields(&self, template: &str, maxfld: usize) -> (usize, Vec<i32>, Vec<i32>) {
        let mut lo = vec![i32::MAX; maxfld];
        let mut hi = vec![-i32::MAX; maxfld];
        let mut n = 0;
        for card in self.cards.iter().filter(|c| !c.is_consumed()) {
            if let Some(fields) = match_keyword(card.c_name(), template, maxfld) {
                n += 1;
                for (i, f) in fields.into_iter().enumerate() {
                    lo[i] = lo[i].min(f);
                    hi[i] = hi[i].max(f);
                }
            }
        }
        (n, lo, hi)
    }

    /// The first card not consumed with keyword `keyword`, ignoring case.
    pub(crate) fn first_visible(&self, keyword: &str) -> Option<&FitsCard> {
        self.cards
            .iter()
            .find(|c| !c.is_consumed() && c.c_name().eq_ignore_ascii_case(keyword))
    }

    /// C's `RetainFits`: protect the current card from being consumed.
    pub(crate) fn protect_current(&mut self) {
        if let Some(card) = self.cards.get_mut(self.position) {
            card.flags.protected = true;
        }
    }

    /// The second part of C's `PurgeWCS`: give every card not consumed
    /// whose keyword `FindWcs` recognizes the flags `USED` alone, so it is
    /// hidden and no longer protected.
    pub(crate) fn consume_wcs_cards(&mut self) {
        for card in &mut self.cards {
            if !card.is_consumed() && is_findwcs_keyword(&card.keyword) {
                card.flags = crate::fitschan::card::CardFlags {
                    consumption: Consumption::Used,
                    ..Default::default()
                };
            }
        }
    }

    /// C's `DeleteCard`: delete the current card, making the next card not
    /// consumed the current one. Does nothing at end-of-file.
    pub(crate) fn delete_card(&mut self) {
        let card = self.position;
        if card >= self.cards.len() {
            return;
        }
        self.move_card(1);
        self.cards.remove(card);
        // The cards after the deleted one move down one place.
        if self.position > card {
            self.position -= 1;
        }
        if self.cards.is_empty() {
            self.position = 0;
        }
    }

    /// C's `InsCard`: with `overwrite`, delete the current card; then insert
    /// `card` in front of the current card (appending at end-of-file), which
    /// stays current. The card is flagged new when the list is marking new
    /// cards (C's `mark_new`).
    pub(crate) fn ins_card(&mut self, mut card: FitsCard, overwrite: bool) {
        if overwrite {
            self.delete_card();
        }
        if self.mark_new {
            card.flags.new_write = true;
            card.flags.new_version = true;
        }
        let pos = self.position.min(self.cards.len());
        self.cards.insert(pos, card);
        self.position = pos + 1;
    }

    /// C's `FindKeyCard`: search forward from the current card for one whose
    /// keyword matches the template `name` (see [`match_keyword`]), leaving
    /// it current, or end-of-file if there is none.
    pub(crate) fn find_key_card(&mut self, name: &str, method: &str) -> AstResult<bool> {
        while let Some(card) = self.current() {
            let matched = match_keyword_checked(card.c_name(), name, method);
            if let Ok(true) = matched {
                return Ok(true);
            }
            // C's loop moves on from a card whose test failed, and only
            // then stops for the error.
            self.move_card(1);
            matched?;
        }
        Ok(false)
    }

    /// C's `SearchCard`: if the card after the current one has keyword
    /// `name`, make it current; otherwise search from the first card with
    /// [`Self::find_key_card`].
    pub(crate) fn search_card(&mut self, name: &str, method: &str) -> AstResult<bool> {
        self.move_card(1);
        if let Some(card) = self.current() {
            // C's `Ustrncmp( CardName, name, FITSNAMLEN )`.
            let a = card
                .c_name()
                .bytes()
                .take(8)
                .map(|c| c.to_ascii_uppercase());
            let b = name.bytes().take(8).map(|c| c.to_ascii_uppercase());
            if a.eq(b) {
                return Ok(true);
            }
        }
        self.clear_card();
        self.find_key_card(name, method)
    }

    /// Return true if the position is at or past the end of the list.
    pub fn at_eof(&self) -> bool {
        self.position >= self.cards.len()
    }

    /// Set an integer keyword value. Overwrites if keyword exists, appends if not.
    pub(crate) fn set_int(&mut self, keyword: &str, value: i64, comment: &str) {
        let card = FitsCard {
            keyword: keyword.to_ascii_uppercase(),
            value: FitsValue::Int(value),
            comment: card_comment(comment),
            flags: crate::fitschan::card::CardFlags::default(),
        };
        self.put_or_append(card);
    }

    /// Set a float keyword value. Overwrites if keyword exists, appends if not.
    pub(crate) fn set_float(&mut self, keyword: &str, value: f64, comment: &str) {
        self.note_written(keyword);
        let card = FitsCard {
            keyword: keyword.to_ascii_uppercase(),
            value: FitsValue::Float(value),
            comment: card_comment(comment),
            flags: crate::fitschan::card::CardFlags::default(),
        };
        self.put_or_append(card);
    }

    /// Set a string keyword value. Overwrites if keyword exists, appends if not.
    pub(crate) fn set_string(&mut self, keyword: &str, value: &str, comment: &str) {
        self.note_written(keyword);
        let card = FitsCard {
            keyword: keyword.to_ascii_uppercase(),
            value: FitsValue::String(value.to_string()),
            comment: card_comment(comment),
            flags: crate::fitschan::card::CardFlags::default(),
        };
        self.put_or_append(card);
    }

    /// Put the cursor where a write inserts the cards it adds: one past the
    /// last WCS card in the FitsChan.
    pub(crate) fn position_write_cursor(&mut self) {
        // Initialize the insertion-point cursor to one past the
        // last existing WCS card in the chan. New cards added by
        // `put_or_append` will land there, which mirrors the C
        // library's effect of inserting freshly-synthesized
        // keywords (MJD-OBS, DATE-OBS, WCSAXES, ...) within the WCS
        // block rather than appending them to the end of the
        // header. Falls back to end-of-list when no WCS card is
        // present in the input.
        //
        // The match set here mirrors C's `FindWcs` (fitschan.c
        // :10710), which leaves out non-canonical keywords (RESTFREQ,
        // EPOCH, ...) that SpecTrans translates, so the C library
        // anchors the cursor on the canonical block and inserts
        // new cards before any non-canonical trailing keyword.
        self.position = self
            .cards
            .iter()
            .rposition(|c| is_findwcs_keyword(&c.keyword))
            .map(|i| i + 1)
            .unwrap_or(self.cards.len());
    }

    /// Store a card as C's `SetValue` does: overwrite a card with the same
    /// keyword, or else insert the card in front of the current card.
    ///
    /// When overwriting, the existing comment is preserved only if the
    /// data value is unchanged. This matches the C library's SetFits: when
    /// a value is re-written identically, the input header's comment
    /// survives; when the value changes, the encoder's new comment is used.
    fn put_or_append(&mut self, mut card: FitsCard) {
        if self.mark_new {
            card.flags.new_write = true;
            card.flags.new_version = true;
        }
        // C's `SearchCard` (fitschan.c:27472) tries the card after the
        // current one, then the first card with the keyword, used or not.
        let matches = |c: &FitsCard| c.keyword.eq_ignore_ascii_case(&card.keyword);
        let found = match self.cards.get(self.position + 1) {
            Some(c) if matches(c) => Some(self.position + 1),
            _ => self.cards.iter().position(matches),
        };
        if let Some(idx) = found {
            // C's `SaveReplaced`: keep a copy of a card that was in the
            // FitsChan before the axis descriptions now being written, so
            // that it can be put back if they are abandoned.
            if self.mark_new && !self.cards[idx].flags.new_version {
                self.replaced.push(ReplacedCard {
                    card: self.cards[idx].clone(),
                    pending_write: true,
                    pending_version: true,
                });
            }
            if self.cards[idx].comment.is_some()
                && same_value_as_written(&self.cards[idx].value, &card.value, &card.keyword)
            {
                card.comment = self.cards[idx].comment.clone();
            }
            // `SetValue` (fitschan.c:28510) leaves the current card as it
            // was, so later new cards still go in front of it.
            self.cards[idx] = card;
        } else {
            // A new keyword goes in front of the current card, which
            // stays current.
            let pos = self.position.min(self.cards.len());
            self.cards.insert(pos, card);
            self.position = pos + 1;
        }
    }

    /// Return an iterator over all cards.
    pub fn iter(&self) -> impl Iterator<Item = &FitsCard> {
        self.cards.iter()
    }

    /// Return a mutating iterator over all cards, for passes that visit every
    /// card in turn (see [`super::wcs_mark`]).
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut FitsCard> {
        self.cards.iter_mut()
    }

    /// Parse multi-line FITS header text into a CardList.
    ///
    /// Each line is parsed as a FITS card, and a line that fails to parse is
    /// skipped without an error.
    /// A card whose keyword name holds an illegal character is kept, and one
    /// whose value has no recognizable type becomes a commentary card holding
    /// the keyword; either is preceded by `ASTWARN` cards describing the
    /// problem.
    pub fn from_header(text: &str) -> AstResult<Self> {
        Ok(Self::from_header_with_warnings(text)?.0)
    }

    /// [`from_header`](Self::from_header), also returning the text of each
    /// `ASTWARN` block stored, in order, as C's `Warn` adds it to the
    /// Channel's warnings.
    pub(crate) fn from_header_with_warnings(text: &str) -> AstResult<(Self, Vec<String>)> {
        let mut list = Self::new();
        let mut warnings = Vec::new();
        for line in text.lines() {
            match FitsCard::split(line) {
                Ok((card, bad_value)) => {
                    // Validate the keyword name (original case, columns 1-8)
                    // and insert ASTWARN cards before the offending card if it
                    // contains an illegal character. Mirrors C `CheckFitsName`
                    // /`Warn`, which run inside `astPutFits`/`SplitCard`
                    // (fitschan.c:32388) so the warning cards precede the bad
                    // card in the FitsChan. Warnings are enabled by default
                    // (the Warnings attribute includes "BadKeyName", Clean is
                    // off).
                    let name_warning = check_fits_name(line);
                    if let Some(text) = &name_warning {
                        // `push_astwarn` inserts in front of the current card,
                        // as C's `InsCard` does. Here the cards are being
                        // appended, so the cursor belongs at the end of the
                        // list — where C's is while `astPutFits` appends.
                        list.position = list.cards.len();
                        list.push_astwarn(text);
                        warnings.push(text.clone());
                    }
                    if bad_value {
                        let text = bad_value_warning(line);
                        list.position = list.cards.len();
                        list.push_astwarn(&text);
                        warnings.push(text);
                    }
                    // The setter `PutFits` hands the card to splits its
                    // keyword name again and warns again of an illegal name;
                    // that block matches the first, so adds no cards.
                    if let Some(text) = name_warning {
                        warnings.push(text);
                    }
                    list.push(card);
                }
                Err(_) => {
                    // Permissive: skip unparseable lines.
                    continue;
                }
            }
        }
        Ok((list, warnings))
    }
}

impl Default for CardList {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// WCS keyword identification
// ---------------------------------------------------------------------------

/// Cursor-anchor predicate mirroring C's `FindWcs` match list
/// (fitschan.c:10904-10960). Used only by [`CardList::position_write_cursor`]
/// to position the new-card insertion cursor: C inserts freshly
/// synthesized WCS cards in front of "the card just past the last
/// FindWcs-recognized keyword in the input". RESTFREQ, the AIPS
/// spelling, is translated by SpecTrans but is not in C's FindWcs
/// list, so C inserts new cards *before* a trailing RESTFREQ card
/// rather than after it.
fn is_findwcs_keyword(keyword: &str) -> bool {
    let kw = keyword.to_ascii_uppercase();

    // Exact-match keywords from FindWcs (with `%0c` alt-letter
    // suffix expansions handled by the optional-trailing-letter
    // logic below).
    let bare = if !kw.is_empty() && kw.as_bytes()[kw.len() - 1].is_ascii_uppercase() {
        // Optional alt-letter suffix: try stripping one letter.
        let stripped = &kw[..kw.len() - 1];
        match stripped {
            "LONPOLE" | "LATPOLE" | "EQUINOX" | "RADESYS" | "RESTFRQ" | "WCSNAME" | "SPECSYS"
            | "SSYSSRC" | "ZSOURCE" | "VELOSYS" | "MJD_AVG" => return true,
            _ => &kw[..],
        }
    } else {
        &kw[..]
    };
    if matches!(
        bare,
        "LONGPOLE"
            | "LONPOLE"
            | "LATPOLE"
            | "EPOCH"
            | "EQUINOX"
            | "MJD-OBS"
            | "DATE-OBS"
            | "TIMESYS"
            | "RADECSYS"
            | "RADESYS"
            | "WCSNAME"
            | "SPECSYS"
            | "SSYSSRC"
            | "ZSOURCE"
            | "VELOSYS"
            | "RESTFRQ"
            | "MJD_AVG"
            | "OBSGEO-X"
            | "OBSGEO-Y"
            | "OBSGEO-Z"
            | "CNPIX1"
            | "CNPIX2"
            | "XPIXELSZ"
            | "YPIXELSZ"
            | "PLTRAH"
            | "PLTRAM"
            | "PLTRAS"
            | "PLTDECD"
            | "PLTDECM"
            | "PLTDECS"
            | "PLTDECSN"
            | "PLTSCALE"
            | "PPO1"
            | "PPO2"
            | "PPO4"
            | "PPO5"
    ) {
        return true;
    }

    // Per-axis WCS keywords (CRPIXn, CRVALn, etc.) and PC/CD/PV/PS
    // matrices, but not the AIPS-specific aliases (RESTFREQ, etc.);
    // DSS-only keywords are enumerated above.
    if let (Some(prefix5), Some(rest)) = (kw.get(..5), kw.get(5..))
        && !rest.is_empty()
    {
        if matches!(prefix5, "CRPIX" | "CRVAL" | "CDELT" | "CTYPE" | "CUNIT")
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        {
            return true;
        }
        if kw.starts_with("CROTA") {
            return true;
        }
    }
    if kw.starts_with("CD") && kw.len() >= 4 {
        let rest = &kw[2..];
        if rest.contains('_') && rest.chars().all(|c| c.is_ascii_digit() || c == '_') {
            return true;
        }
        if rest.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    if kw.starts_with("PC") && kw.len() >= 4 {
        let rest = &kw[2..];
        if rest.contains('_') && rest.chars().all(|c| c.is_ascii_digit() || c == '_') {
            return true;
        }
        if rest.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    if (kw.starts_with("PV") || kw.starts_with("PS")) && kw.len() >= 4 {
        let rest = &kw[2..];
        if rest.contains('_') && rest.chars().all(|c| c.is_ascii_digit() || c == '_') {
            return true;
        }
    }
    if kw.starts_with("PROJP") {
        return true;
    }
    if kw.starts_with("AMDX") || kw.starts_with("AMDY") {
        return true;
    }
    if kw.starts_with("PPO") && kw.len() >= 4 {
        let rest = &kw[3..];
        if rest.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    if kw.len() >= 5 && kw.starts_with('C') && kw.as_bytes()[1].is_ascii_digit() {
        let suffix = &kw[2..];
        if suffix.starts_with("VAL")
            || suffix.starts_with("PIX")
            || suffix.starts_with("ELT")
            || suffix.starts_with("YPE")
            || suffix.starts_with("NIT")
        {
            return true;
        }
    }

    false
}

/// Is the value of a card being overwritten unchanged, as C's `SetFits`
/// decides whether to keep the card's comment?
///
/// The existing value is converted to the new value's type, as `CnvValue`
/// converts it for a getter, and the two are then compared as that type:
/// floating values with `astEQUAL`, strings as `Similar` compares them, the
/// others exactly. So an integer card rewritten as the same floating value is
/// unchanged, and a value that does not convert has changed. An undefined
/// value is unchanged only if the card's value was undefined; a continuation
/// or commentary card never keeps its comment this way.
fn same_value_as_written(existing: &FitsValue, new: &FitsValue, keyword: &str) -> bool {
    use super::card_value::{Got, Want, cnv_type};
    let want = match new {
        FitsValue::Int(_) => Want::Int,
        FitsValue::KInt(_) => Want::KInt,
        FitsValue::Float(_) => Want::Float,
        FitsValue::String(_) => Want::String,
        FitsValue::Logical(_) => Want::Logical,
        FitsValue::ComplexFloat(..) => Want::ComplexF,
        FitsValue::ComplexInt(..) => Want::ComplexI,
        FitsValue::Undef => return matches!(existing, FitsValue::Undef),
        FitsValue::Continue(_) | FitsValue::Comment(_) => return false,
    };
    let Ok(Some(got)) = cnv_type(Some(existing), want, 0, keyword) else {
        return false;
    };
    match (got, new) {
        (Got::Int(a), FitsValue::Int(b)) => i64::from(a) == *b,
        (Got::KInt(a), FitsValue::KInt(b)) => a == *b,
        (Got::Float(a), FitsValue::Float(b)) => floats_similar(a, *b),
        (Got::Str(a), FitsValue::String(b)) => a.trim_end().eq_ignore_ascii_case(b.trim_end()),
        (Got::Logical(a), FitsValue::Logical(b)) => a == *b,
        (Got::ComplexF(ra, ia), FitsValue::ComplexFloat(rb, ib)) => {
            floats_similar(ra, *rb) && floats_similar(ia, *ib)
        }
        (Got::ComplexI(ra, ia), FitsValue::ComplexInt(rb, ib)) => {
            i64::from(ra) == *rb && i64::from(ia) == *ib
        }
        _ => false,
    }
}

/// Check if two floats are "the same value" for comment-preservation.
///
/// Mirrors C's `EQUAL` macro (object.h ~244, fitschan.c ~1389):
///   `fabs(a - b) <= 1.0E5 * max((|a| + |b|) * DBL_EPSILON, DBL_MIN)`
///
/// This is what C's `SetFits` (fitschan.c:15744) compares against
/// when deciding whether to preserve an existing card's comment on
/// overwrite. The 1e5 multiplier on machine epsilon gives roughly
/// `1.1e-11 * (|a| + |b|)` of absolute tolerance, generous enough
/// to absorb the kind of FP residue a `pixel → IWC → spectral`
/// re-derivation can accumulate (~5e-9 relative on a 1.4204e9 Hz
/// CRVAL, for instance).
fn floats_similar(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    let scale = (a.abs() + b.abs()) * f64::EPSILON;
    let tol = 1.0e5 * scale.max(f64::MIN_POSITIVE);
    (a - b).abs() <= tol
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A failed write puts back each card it replaced, in its place, and a
    /// replaced card whose keyword the write then removed comes back at the
    /// end, as C's `FixReplaced` appends it. The current card is kept.
    #[test]
    fn a_failed_write_puts_back_replaced_cards() {
        let mut cards = CardList::from_header(
            "NAXIS1  =                  100\nCRVAL1  =                    5 / mine\n\
             CRPIX2  =                  7.5 / also mine\nNAXIS2  =                  200",
        )
        .unwrap();
        cards.set_position(3);
        cards.begin_marking_new();
        cards.set_float("CRVAL1", 10.0, "new");
        cards.set_float("CRPIX2", 100.0, "new");
        cards.set_float("CDELT1", -0.001, "new");
        assert!(cards.delete("CRPIX2"));
        cards.fix_new(NewScope::Write, true);
        cards.end_marking_new();
        let got: Vec<(String, Option<f64>)> = cards
            .iter()
            .map(|c| (c.keyword.clone(), cards_float(c)))
            .collect();
        assert_eq!(
            got,
            [
                ("NAXIS1".to_string(), Some(100.0)),
                ("CRVAL1".to_string(), Some(5.0)),
                ("NAXIS2".to_string(), Some(200.0)),
                ("CRPIX2".to_string(), Some(7.5)),
            ]
        );
    }

    /// A write that succeeds keeps its replacements and forgets the copies.
    #[test]
    fn a_successful_write_keeps_its_replacements() {
        let mut cards = CardList::from_header("CRVAL1  =                    5 / mine").unwrap();
        cards.begin_marking_new();
        cards.set_float("CRVAL1", 10.0, "new");
        cards.fix_new(NewScope::Write, false);
        cards.fix_new(NewScope::Version, false);
        cards.end_marking_new();
        cards.fix_replaced(true, true, false);
        assert!(cards.replaced.is_empty());
        assert_eq!(cards.get_float("CRVAL1"), Some(10.0));
    }

    /// An overwritten card keeps its comment when the new value is the old
    /// one converted to the new value's type, as C's `SetFits` compares them:
    /// an integer card rewritten as the same floating value keeps its
    /// comment, and one rewritten with another value takes the new comment.
    #[test]
    fn an_integer_card_rewritten_with_the_same_float_keeps_its_comment() {
        let mut cards =
            CardList::from_header("PV1_1   =                    1 / Diffraction order").unwrap();
        cards.set_float("PV1_1", 1.0, "Projection parameter");
        assert_eq!(
            cards.find("PV1_1").unwrap().comment.as_deref(),
            Some("Diffraction order")
        );
        cards.set_float("PV1_1", 2.0, "Projection parameter");
        assert_eq!(
            cards.find("PV1_1").unwrap().comment.as_deref(),
            Some("Projection parameter")
        );
    }

    fn cards_float(c: &FitsCard) -> Option<f64> {
        let mut l = CardList::new();
        l.cards.push(c.clone());
        l.get_float(&c.keyword)
    }

    fn sample_header() -> &'static str {
        "SIMPLE  =                    T / Fits standard\n\
         BITPIX  =                  -32 / Bits per pixel\n\
         NAXIS   =                    2 / Number of axes\n\
         NAXIS1  =                  100 / Length of axis 1\n\
         NAXIS2  =                  200 / Length of axis 2\n\
         CRVAL1  =     266.416666666667 / Reference value\n\
         CTYPE1  = 'RA---TAN'           / Axis type\n\
         END"
    }

    #[test]
    fn from_header_parses_cards() {
        let list = CardList::from_header(sample_header()).unwrap();
        // END is stored as an ordinary commentary card, so 8 cards total.
        assert_eq!(list.len(), 8);
        assert!(!list.is_empty());
    }

    #[test]
    fn find_locates_keyword_case_insensitive() {
        let list = CardList::from_header(sample_header()).unwrap();
        let card = list.find("naxis").unwrap();
        assert_eq!(card.keyword, "NAXIS");
        assert_eq!(card.value, FitsValue::Int(2));

        let card = list.find("CTYPE1").unwrap();
        assert_eq!(card.value, FitsValue::String("RA---TAN".into()));
    }

    #[test]
    fn find_returns_none_for_missing() {
        let list = CardList::from_header(sample_header()).unwrap();
        assert!(list.find("MISSING").is_none());
    }

    #[test]
    fn put_with_overwrite_replaces() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        let original_len = list.len();
        let naxis = list.iter().position(|c| c.keyword == "NAXIS").unwrap();
        list.set_position(naxis);
        let new_card = FitsCard {
            keyword: "NAXIS".to_string(),
            value: FitsValue::Int(3),
            comment: Some("Changed".to_string()),
            flags: crate::fitschan::card::CardFlags::default(),
        };
        list.put(new_card, true);
        assert_eq!(list.len(), original_len);
        assert_eq!(list.position(), naxis + 1);
        let card = list.find("NAXIS").unwrap();
        assert_eq!(card.value, FitsValue::Int(3));
        assert_eq!(card.comment, Some("Changed".to_string()));
    }

    #[test]
    fn put_without_overwrite_inserts() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        let original_len = list.len();
        list.set_position(2);
        let new_card = FitsCard {
            keyword: "NEWKEY".to_string(),
            value: FitsValue::Int(99),
            comment: None,
            flags: crate::fitschan::card::CardFlags::default(),
        };
        list.put(new_card, false);
        assert_eq!(list.len(), original_len + 1);
        // Inserted at position 2.
        assert_eq!(list.cards[2].keyword, "NEWKEY");
    }

    #[test]
    fn delete_removes_card() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        let original_len = list.len();
        assert!(list.delete("NAXIS1"));
        assert_eq!(list.len(), original_len - 1);
        assert!(list.find("NAXIS1").is_none());
    }

    #[test]
    fn delete_returns_false_for_missing() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        assert!(!list.delete("MISSING"));
    }

    #[test]
    fn get_int_extracts_value() {
        let list = CardList::from_header(sample_header()).unwrap();
        assert_eq!(list.get_int("NAXIS"), Some(2));
        assert_eq!(list.get_int("NAXIS1"), Some(100));
        assert_eq!(list.get_int("MISSING"), None);
    }

    #[test]
    fn get_float_extracts_value() {
        let list = CardList::from_header(sample_header()).unwrap();
        let crval = list.get_float("CRVAL1").unwrap();
        assert!((crval - 266.416666666667).abs() < 1e-10);
        // Integer card should also work via conversion.
        assert_eq!(list.get_float("NAXIS"), Some(2.0));
    }

    #[test]
    fn get_string_extracts_value() {
        let list = CardList::from_header(sample_header()).unwrap();
        assert_eq!(list.get_string("CTYPE1"), Some("RA---TAN".to_string()));
        assert_eq!(list.get_string("NAXIS"), None); // not a string
    }

    #[test]
    fn get_logical_extracts_value() {
        let list = CardList::from_header(sample_header()).unwrap();
        assert_eq!(list.get_logical("SIMPLE"), Some(true));
        assert_eq!(list.get_logical("NAXIS"), None); // not a logical
    }

    #[test]
    fn find_next_advances_position() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        list.rewind();
        // Find NAXIS (should be at index 2).
        let card = list.find_next("NAXIS").unwrap();
        assert_eq!(card.value, FitsValue::Int(2));
        // Position should be past NAXIS (index 3).
        assert_eq!(list.position(), 3);
        // find_next again from current position should not find plain NAXIS.
        assert!(list.find_next("NAXIS").is_none());
    }

    #[test]
    fn rewind_resets_position() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        list.set_position(5);
        assert_eq!(list.position(), 5);
        list.rewind();
        assert_eq!(list.position(), 0);
    }

    #[test]
    fn at_eof() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        assert!(!list.at_eof());
        list.set_position(list.len());
        assert!(list.at_eof());
    }

    #[test]
    fn delete_at_position() {
        let mut list = CardList::from_header(sample_header()).unwrap();
        let original_len = list.len();
        // Position 0 is SIMPLE.
        list.set_position(0);
        list.delete_at_position();
        assert_eq!(list.len(), original_len - 1);
        // First card should now be BITPIX.
        assert_eq!(list.cards[0].keyword, "BITPIX");
    }

    #[test]
    fn iter_yields_all_cards() {
        let list = CardList::from_header(sample_header()).unwrap();
        let keywords: Vec<&str> = list.iter().map(|c| c.keyword.as_str()).collect();
        assert_eq!(
            keywords,
            vec![
                "SIMPLE", "BITPIX", "NAXIS", "NAXIS1", "NAXIS2", "CRVAL1", "CTYPE1", "END"
            ]
        );
    }

    /// An empty line is a blank card, as C's FitsChan stores one: reading a
    /// header line by line through a source function, C counts each in Ncard
    /// and writes it back out as 80 spaces.
    #[test]
    fn from_header_keeps_empty_lines_as_blank_cards() {
        let text = "NAXIS   =                    2 / Number of axes\n\n\nEND\n";
        let list = CardList::from_header(text).unwrap();
        let keywords: Vec<&str> = list.iter().map(|c| c.keyword.as_str()).collect();
        assert_eq!(keywords, ["NAXIS", "", "", "END"]);
    }

    // -----------------------------------------------------------------
    // push_astwarn (C `Warn`, fitschan.c:35119-35296)
    // -----------------------------------------------------------------

    fn int_card(keyword: &str, value: i64) -> FitsCard {
        FitsCard {
            keyword: keyword.to_string(),
            value: FitsValue::Int(value),
            comment: None,
            flags: crate::fitschan::card::CardFlags::default(),
        }
    }

    fn keywords_of(list: &CardList) -> Vec<String> {
        list.iter().map(|c| c.keyword.clone()).collect()
    }

    fn astwarn_values(list: &CardList) -> Vec<String> {
        list.iter()
            .filter(|c| c.keyword == "ASTWARN")
            .map(|c| match &c.value {
                FitsValue::String(s) => s.clone(),
                other => panic!("ASTWARN card holds {other:?}"),
            })
            .collect()
    }

    /// C `Warn` writes each card with `astSetFitsS( ..., overwrite = 0 )`,
    /// which `InsCard` inserts in front of the current card, leaving that card
    /// current. So the block lands before the card at the current position,
    /// and the position follows its card down the list.
    #[test]
    fn push_astwarn_inserts_before_the_current_card() {
        let mut list = CardList::new();
        list.push(int_card("NAXIS1", 512));
        list.push(int_card("NAXIS2", 512));
        list.set_position(1); // current card = NAXIS2

        list.push_astwarn("short warning");

        assert_eq!(
            keywords_of(&list),
            vec!["NAXIS1", "ASTWARN", "ASTWARN", "ASTWARN", "NAXIS2"]
        );
        // The current card is still NAXIS2, now at index 4.
        assert_eq!(list.position(), 4);
    }

    /// Consecutive warnings chain into a growing run of blocks in front of the
    /// same card, because each insertion carries the position with it.
    #[test]
    fn consecutive_push_astwarn_calls_chain_before_the_same_card() {
        let mut list = CardList::new();
        list.push(int_card("NAXIS1", 512));
        list.push(int_card("NAXIS2", 512));
        list.set_position(1);

        list.push_astwarn("first warning");
        list.push_astwarn("second warning");

        assert_eq!(
            astwarn_values(&list),
            vec![" ", "first warning", " ", " ", "second warning", " "]
        );
        assert_eq!(keywords_of(&list).last().unwrap(), "NAXIS2");
        assert_eq!(list.position(), 7);
    }

    /// C dedups on the whole block: the first line is searched for anywhere in
    /// the list, then every later line must be on the *next* card
    /// (fitschan.c:35217-35247). An identical block is not repeated.
    #[test]
    fn push_astwarn_skips_an_identical_existing_block() {
        let text = "The FITS keyword name ('sys.') contains an illegal character ('.').";
        let mut list = CardList::new();
        list.push(int_card("NAXIS1", 512));
        list.set_position(0);
        list.push_astwarn(text);
        let after_first = astwarn_values(&list);

        list.push_astwarn(text);

        assert_eq!(astwarn_values(&list), after_first);
    }

    /// Two blocks whose first lines differ but whose *second* lines are
    /// identical must both be stored: the adjacency requirement means matching
    /// only the shared trailing line is not a match.
    #[test]
    fn push_astwarn_stores_blocks_that_share_a_trailing_line() {
        let first = "Projection parameter PV2_1 found, but is not used by -TAN projections.";
        let second = "Projection parameter PV2_2 found, but is not used by -TAN projections.";
        let mut list = CardList::new();
        list.push(int_card("NAXIS2", 512));
        list.set_position(0);

        list.push_astwarn(first);
        list.push_astwarn(second);

        let values = astwarn_values(&list);
        assert_eq!(
            values.len(),
            8,
            "two 4-card blocks expected, got {values:?}"
        );
        assert!(
            values[1].contains("PV2_1") && values[5].contains("PV2_2"),
            "both blocks must be stored, got {values:?}"
        );
        assert_eq!(values[2], values[6], "shared trailing line");
    }

    /// The dedup probe rewinds to search but must leave the position where it
    /// found it, mirroring `astSetCard( this, icard )` at fitschan.c:35249.
    #[test]
    fn push_astwarn_dedup_probe_does_not_move_the_position() {
        let text = "a repeated warning";
        let mut list = CardList::new();
        list.push(int_card("NAXIS1", 512));
        list.push(int_card("NAXIS2", 512));
        list.set_position(0);
        list.push_astwarn(text);
        let pos = list.position();

        // Second call dedups and returns without writing.
        list.push_astwarn(text);

        assert_eq!(list.position(), pos);
    }
}

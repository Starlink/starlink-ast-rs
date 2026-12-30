// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Work space for the intermediate results of a transformation.

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};

/// The most values that a thread keeps between uses, over all its buffers:
/// 8 megabytes.
const MAX_KEPT: usize = 1 << 20;

thread_local! {
    /// The buffers of this thread that are not in use.
    static SPARE: RefCell<Vec<Vec<f64>>> = const { RefCell::new(Vec::new()) };
}

/// A block of values whose memory goes back to its thread when it is dropped,
/// for the next `Scratch` to use.
///
/// A transformation needs work space of the same few sizes for every batch of
/// points. An allocator may return a block this large to the system as soon as
/// it is freed, as macOS's does, and then each batch pays to have it mapped
/// and cleared again.
///
/// **The values are whatever the last user left**, so each must be written
/// before it is read. A debug build fills the block with NaN to show up any
/// that is not.
pub(crate) struct Scratch {
    /// At least `len` values.
    data: Vec<f64>,
    len: usize,
}

impl Scratch {
    /// Work space for `len` values.
    pub(crate) fn new(len: usize) -> Self {
        // The last buffer returned is the first reused, so that a chain of
        // nested transformations finds the same buffers at each batch. A
        // thread that is ending has none.
        let mut data = SPARE
            .try_with(|spare| spare.borrow_mut().pop())
            .ok()
            .flatten()
            .unwrap_or_default();
        if data.len() < len {
            // Nothing in the old buffer is wanted, so it is not grown in
            // place, which would copy it.
            data = vec![0.0; len];
        }
        if cfg!(debug_assertions) {
            data[..len].fill(f64::NAN);
        }
        Self { data, len }
    }
}

impl Deref for Scratch {
    type Target = [f64];

    #[inline]
    fn deref(&self) -> &[f64] {
        &self.data[..self.len]
    }
}

impl DerefMut for Scratch {
    #[inline]
    fn deref_mut(&mut self) -> &mut [f64] {
        &mut self.data[..self.len]
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let data = std::mem::take(&mut self.data);
        // A failure means that the thread is ending, and frees the buffer.
        let _ = SPARE.try_with(|spare| {
            let mut spare = spare.borrow_mut();
            let kept: usize = spare.iter().map(Vec::len).sum();
            if !data.is_empty() && kept + data.len() <= MAX_KEPT {
                spare.push(data);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spare_lengths() -> Vec<usize> {
        SPARE.with_borrow(|spare| spare.iter().map(Vec::len).collect())
    }

    #[test]
    fn a_dropped_buffer_is_used_again() {
        SPARE.take();
        let first = Scratch::new(100);
        let at = first.as_ptr();
        drop(first);
        assert_eq!(spare_lengths(), [100]);

        let second = Scratch::new(60);
        assert_eq!((second.as_ptr(), second.len()), (at, 60));
        assert!(spare_lengths().is_empty());
    }

    #[test]
    fn buffers_in_use_together_are_distinct() {
        SPARE.take();
        let mut outer = Scratch::new(8);
        outer.fill(1.0);
        let mut inner = Scratch::new(8);
        inner.fill(2.0);
        assert_eq!(*outer, [1.0; 8]);
        drop(inner);
        drop(outer);
        assert_eq!(spare_lengths(), [8, 8]);
    }

    #[test]
    fn a_buffer_too_small_is_replaced() {
        SPARE.take();
        drop(Scratch::new(10));
        drop(Scratch::new(20));
        assert_eq!(spare_lengths(), [20]);
    }

    #[test]
    fn a_thread_keeps_a_bounded_amount() {
        SPARE.take();
        drop(Scratch::new(0));
        drop(Scratch::new(MAX_KEPT + 1));
        assert!(spare_lengths().is_empty());

        let (a, b) = (Scratch::new(MAX_KEPT), Scratch::new(1));
        drop(a);
        drop(b);
        assert_eq!(spare_lengths(), [MAX_KEPT]);
    }
}

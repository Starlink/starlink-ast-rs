// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The allocator of this test program, which counts what is allocated.
//!
//! It counts per thread, so that a test is not disturbed by the others that
//! run beside it, and per [`Account`], which several threads can share.
//!
//! An account holds the blocks its threads allocate until any thread frees
//! them, and takes no notice of its threads freeing a block that was not
//! theirs. The standard library keeps a map of the live threads whose nodes
//! one thread allocates and another frees, so a sum of the bytes a thread
//! allocates and frees depends on what other tests are running.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};

/// The system allocator, counting the bytes each thread has allocated less
/// those it has freed, the most that has been, and the bytes charged to each
/// account.
struct Counting;

thread_local! {
    static CURRENT: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static ACCOUNT: Cell<Option<&'static Account>> = const { Cell::new(None) };
}

fn record(delta: isize) {
    let _ = CURRENT.try_with(|c| {
        let now = c.get() + delta;
        c.set(now);
        let _ = PEAK.try_with(|p| p.set(p.get().max(now)));
    });
}

/// What precedes every block: the account it is charged to.
type Header = Option<&'static Account>;

/// The layout of a block of `layout` with its header, and the offset of the
/// block in it, which keeps the block's alignment. The header is at the start.
fn with_header(layout: Layout) -> Option<(Layout, usize)> {
    Layout::new::<Header>().extend(layout).ok()
}

// SAFETY: every call is forwarded to the system allocator with the layout
// `with_header` gives, which has room for the header and then a block of the
// layout asked for, at its alignment. `alloc` writes the header of every
// block, so it can be read until the block is freed. The counters are atomics
// and thread-local cells with no destructors.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some((whole, offset)) = with_header(layout) else {
            return std::ptr::null_mut();
        };
        let start = unsafe { System.alloc(whole) };
        if start.is_null() {
            return start;
        }
        let account: Header = ACCOUNT.try_with(Cell::get).ok().flatten();
        unsafe { start.cast::<Header>().write(account) };
        record(layout.size() as isize);
        if let Some(account) = account {
            account.add(layout.size() as isize);
        }
        unsafe { start.add(offset) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let (whole, offset) = with_header(layout).expect("the layout it was allocated with");
        let start = unsafe { ptr.sub(offset) };
        record(-(layout.size() as isize));
        if let Some(account) = unsafe { start.cast::<Header>().read() } {
            account.add(-(layout.size() as isize));
        }
        unsafe { System.dealloc(start, whole) }
    }

    /// The block stays charged to the account it was allocated under.
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let (whole, offset) = with_header(layout).expect("the layout it was allocated with");
        let Some(new_whole) = offset.checked_add(new_size) else {
            return std::ptr::null_mut();
        };
        let start = unsafe { System.realloc(ptr.sub(offset), whole, new_whole) };
        if start.is_null() {
            return start;
        }
        let delta = new_size as isize - layout.size() as isize;
        record(delta);
        if let Some(account) = unsafe { start.cast::<Header>().read() } {
            account.add(delta);
        }
        unsafe { start.add(offset) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most bytes `f` has allocated at once beyond what was allocated when
/// it started, on this thread.
pub fn peak_during<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = CURRENT.with(Cell::get);
    PEAK.with(|p| p.set(base));
    let r = f();
    (r, (PEAK.with(Cell::get) - base) as usize)
}

/// The bytes that the threads charged to it have allocated and no thread has
/// freed.
pub struct Account(AtomicIsize);

impl Account {
    /// An account that nothing is charged to.
    pub const fn new() -> Self {
        Account(AtomicIsize::new(0))
    }

    /// Charge what this thread allocates from here on, in its thread-local
    /// values' destructors too, to this account.
    pub fn charge_this_thread(&'static self) {
        ACCOUNT.with(|a| a.set(Some(self)));
    }

    /// The bytes held now.
    pub fn bytes(&self) -> isize {
        self.0.load(Ordering::SeqCst)
    }

    fn add(&self, delta: isize) {
        self.0.fetch_add(delta, Ordering::SeqCst);
    }
}

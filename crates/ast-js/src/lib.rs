// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The JavaScript binding of `starlink-ast`.
//!
//! This crate is the binding's plain-Rust layer: it takes and returns Rust
//! types only, checks the arguments JavaScript can get wrong, converts them,
//! and holds no library logic. A failure is a [`Fault`], which the WebAssembly
//! wrappers turn into the matching JavaScript error.

pub mod fault;
pub mod fits;
pub mod frameset;
pub mod grf;
pub mod objects;
pub mod plot;
pub mod points;
pub mod whole;

#[cfg(target_arch = "wasm32")]
mod wasm;

pub use fault::{Fault, Outcome};

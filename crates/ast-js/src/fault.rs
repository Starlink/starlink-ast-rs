// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Why a call failed.

use starlink_ast::error::AstError;

/// Why a call failed: the library's error, or misuse the binding found before
/// calling the library.
#[derive(Debug)]
pub enum Fault {
    /// The library failed; JavaScript sees an `AstError` carrying its code.
    Ast(AstError),
    /// A count, length or number out of range; JavaScript sees a
    /// `RangeError`.
    Range(String),
    /// An argument of the wrong kind; JavaScript sees a `TypeError`.
    Type(String),
    /// An object of a class this release has no wrapper for; JavaScript sees
    /// a plain `Error`.
    Unsupported(String),
}

impl From<AstError> for Fault {
    fn from(error: AstError) -> Self {
        Fault::Ast(error)
    }
}

/// The result of a binding call.
pub type Outcome<T> = Result<T, Fault>;

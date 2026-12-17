// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Print each AST class and its parents, one class per line, as
//! `starlink_ast::classes::class_is_a` follows them.
//!
//! `tools/oracle_fixtures/check_class_parents.sh` compares the output with the
//! C headers.

fn main() {
    for (class, parents) in starlink_ast::classes::class_parents() {
        println!("{class} {}", parents.join(" "));
    }
}

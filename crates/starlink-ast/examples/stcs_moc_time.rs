// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Time `Moc::add_region` on the documents of the STC-S corpus.
//!
//! Usage: `cargo run --release -p starlink-ast --example stcs_moc_time -- <fixtures-dir> <exhaustive-max>`
//!
//! `<fixtures-dir>` is `crates/starlink-ast/tests/fixtures`, whose `stcs/corpus.txt` names the
//! documents; the first word of each line that is neither blank nor a comment is a document
//! whose text is `stcs/<name>.stcs`.
//! Each is read through an `StcsChan` with `StcsArea` set at report level 3; a document that
//! does not read to a Region is passed over.
//!
//! The Region is added with `CmpOperator::Or` to a new `Moc` at `MaxOrder` 8, 10 and 12 with
//! `MinOrder` at its default (the `default` setting), and at each of those orders no greater
//! than `<exhaustive-max>` (at least 8) to a `Moc` whose `MinOrder` equals its `MaxOrder`
//! (the `exhaustive` setting).
//! If an add fails, the document's remaining Mocs are not built.
//!
//! Each Moc built prints one tab-separated row on standard output,
//!
//! ```text
//! document  order  setting  seconds  moclength  xor
//! ```
//!
//! where `seconds` is the wall time of the `add_region` call alone, with six decimals, and
//! `xor` is `-` on a `default` row.
//! On an `exhaustive` row it is the `moc_length` of a clone of the default Moc after the
//! exhaustive one is added to it with `CmpOperator::Xor`, which is 0 when the two hold the same
//! cells.

use std::fs;
use std::path::Path;
use std::process::exit;
use std::time::Instant;

use starlink_ast::error::AstResult;
use starlink_ast::regions::{CmpOperator, Moc, Region};
use starlink_ast::{Channel, ReportLevel, StcsChan};

const ORDERS: [i32; 3] = [8, 10, 12];

fn usage() -> ! {
    eprintln!("usage: stcs_moc_time <fixtures-dir> <exhaustive-max>   (the maximum at least 8)");
    exit(2);
}

/// A new Moc with `region` added at `max_order`, and at `min_order` when it is given, with the
/// seconds the add took.
fn add(region: &dyn Region, max_order: i32, min_order: Option<i32>) -> AstResult<(Moc, f64)> {
    let mut moc = Moc::new();
    moc.set_max_order(max_order)?;
    if let Some(min_order) = min_order {
        moc.set_min_order(min_order);
    }
    let start = Instant::now();
    moc.add_region(CmpOperator::Or, region)?;
    Ok((moc, start.elapsed().as_secs_f64()))
}

/// Print the rows for one document, stopping at the first order whose add fails.
fn build_mocs(name: &str, region: &dyn Region, exhaustive_max: i32) -> AstResult<()> {
    for order in ORDERS {
        let (moc, seconds) = add(region, order, None)?;
        println!(
            "{name}\t{order}\tdefault\t{seconds:.6}\t{}\t-",
            moc.moc_length()?
        );
        if order <= exhaustive_max {
            let (exhaustive, seconds) = add(region, order, Some(order))?;
            let mut diff = moc.clone();
            diff.add_region(CmpOperator::Xor, &exhaustive)?;
            println!(
                "{name}\t{order}\texhaustive\t{seconds:.6}\t{}\t{}",
                exhaustive.moc_length()?,
                diff.moc_length()?
            );
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        usage();
    }
    let exhaustive_max = match args[1].parse::<i32>() {
        Ok(n) if n >= 8 => n,
        _ => usage(),
    };
    let dir = Path::new(&args[0]).join("stcs");
    let corpus = fs::read_to_string(dir.join("corpus.txt")).unwrap_or_else(|e| {
        eprintln!("cannot read {}: {e}", dir.join("corpus.txt").display());
        exit(2);
    });
    for line in corpus.lines() {
        let Some(name) = line
            .split_whitespace()
            .next()
            .filter(|w| !w.starts_with('#'))
        else {
            continue;
        };
        let path = dir.join(format!("{name}.stcs"));
        let text = fs::read_to_string(&path).unwrap_or_else(|e| {
            eprintln!("cannot read {}: {e}", path.display());
            exit(2);
        });
        let mut chan = StcsChan::from_string(&text);
        chan.config_mut().set_report_level(ReportLevel::All);
        chan.set_stcs_area(true);
        chan.set_stcs_coords(false);
        chan.set_stcs_props(false);
        let Ok(Some(obj)) = chan.read() else {
            continue;
        };
        let Some(region) = obj.as_region() else {
            continue;
        };
        // A failed add ends the document's rows; the rows already printed stand.
        let _ = build_mocs(name, region, exhaustive_max);
    }
}

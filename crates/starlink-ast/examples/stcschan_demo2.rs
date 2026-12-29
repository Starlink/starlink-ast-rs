// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A demonstration of writing STC metadata encoded in the STC-S linear
//! string format.
//!
//! This program reads a set of FITS-WCS headers from a text file, and
//! writes an STC-S description of the region covered by the FITS file to
//! standard output.
//!
//!     cargo run -p starlink-ast --example stcschan_demo2 -- \
//!         crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-pv0.head
//!
//! The argument is the path to a text file holding a set of FITS-WCS
//! headers.
//!
//! The simple approach used here reports an error if the FITS headers
//! describe a WCS in which some pixels have invalid WCS axis values (such
//! as most all-sky maps).

// C: src/stcschan-demo2.c, step for step. Its source function and the
// ChannelData that passes the file to it are the header text handed to the
// FitsChan here, its sink is the StcsChan's string sink, and its AST object
// context is Rust's ownership.

use std::fmt::Write as _;

use starlink_ast::error::AstResult;
use starlink_ast::frames::FrameRef;
use starlink_ast::regions::{BoxRegionBuilder, Region};
use starlink_ast::{AnyObject, Channel, FitsChan, ReportLevel, StcsChan};

/// The usage message, shown for `--help`.
pub const USAGE: &str = "\
Usage: stcschan_demo2 <header-file>

   <header-file>: The path to a text file containing a set of FITS-WCS
   headers.
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help") {
        print!("{USAGE}");
        return;
    }
    match run(&args) {
        Ok((text, status)) => {
            print!("{text}");
            std::process::exit(status);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// Run the demonstration on `args`, the command-line arguments after the
/// program name, returning the text it displays and the exit status: 1
/// after the usage message, a file that cannot be opened or read as a FrameSet,
/// or a missing NAXIS keyword, as the C program exits, and 0 otherwise.
///
/// # Errors
///
/// Passes on any error from reading the headers, mapping the pixel grid
/// into the WCS or writing the STC-S description.
pub fn run(args: &[String]) -> AstResult<(String, i32)> {
    let mut out = String::new();

    // Check a file was given, and read it.
    let Some(file) = args.first() else {
        out.push_str("Usage: stcschan_demo2 <header-file>\n");
        return Ok((out, 1));
    };
    let Ok(text) = std::fs::read_to_string(file) else {
        writeln!(out, "Failed to open input file '{file}'.").unwrap();
        return Ok((out, 1));
    };

    // Create a FitsChan, the object that converts external FITS headers
    // into corresponding AST Objects, holding the headers, and read an
    // object from it.
    let mut fchan = FitsChan::from_header(&text)?;
    let object = fchan.read()?;

    // Check an object was read, and that it is a FrameSet rather than some
    // other class of object.
    let frameset = match object {
        None => {
            writeln!(out, "Failed to read an AST Object from file '{file}'.").unwrap();
            return Ok((out, 1));
        }
        Some(AnyObject::FrameSet(frameset)) => frameset,
        Some(object) => {
            writeln!(
                out,
                "Expected a FrameSet but read a {} from file '{file}'.",
                object.class_name()
            )
            .unwrap();
            return Ok((out, 1));
        }
    };

    // The Frame describing the world coordinate system is the current
    // Frame of the FrameSet read from the headers, the Frame describing
    // pixel coordinates is its base Frame, and the Mapping from pixel to
    // world coordinates is the one from its base to its current Frame.
    let wcsfrm = frameset.frame(FrameRef::Current)?;
    let pixfrm = frameset.frame(FrameRef::Base)?;
    let pix2wcs = frameset.mapping(FrameRef::Base, FrameRef::Current)?;
    let naxis = pixfrm.naxes();

    // The pixel coordinates at the lower left corner of the first pixel
    // and the upper right corner of the last, from the NAXISi keywords.
    let mut p1 = Vec::with_capacity(naxis);
    let mut p2 = Vec::with_capacity(naxis);
    for axis in 1..=naxis {
        let keyword = format!("NAXIS{axis}");
        p1.push(0.5);
        match fchan.get_fits_f(Some(&keyword))? {
            Some(n) => p2.push(n + 0.5),
            None => {
                writeln!(out, "Keyword '{keyword}' not found in header").unwrap();
                return Ok((out, 1));
            }
        }
    }

    // Create a Box describing the rectangle of pixel coordinates the pixel
    // array covers, and map it into the world coordinate system: the
    // Mapping is "pix2wcs", and the axes of the resulting Region are
    // described by "wcsfrm".
    let pixbox = BoxRegionBuilder::from_dyn_bounds(pixfrm.snapshot(), &p1, &p2)?.build()?;
    let wcsbox = pixbox.map_region(pix2wcs.as_ref(), wcsfrm)?;

    // Create a StcsChan, the object that converts between external STC-S
    // descriptions and their corresponding AST Objects, writing to a
    // string. Also tell it to store all warnings generated by the
    // conversion for later use. Its other attributes keep their default
    // values.
    let mut schan = StcsChan::with_string_sink();
    schan.config_mut().set_report_level(ReportLevel::All);

    // Write the Region out as an STC-S description.
    let object = AnyObject::from_mapping(wcsbox.as_ref()).expect("a Region is an AnyObject");
    if schan.write(&object)? == 0 {
        out.push_str("Failed to convert the Region into an STC-S description.\n");
    }

    // Display any warnings the StcsChan recorded while converting the
    // Region into an STC-S description. The warnings KeyMap holds them
    // under the keys Warning_1, Warning_2, ...
    let warnings = schan.warnings();
    out.push_str(&schan.into_string());
    if let Some(warnings) = warnings {
        out.push_str("\nThe following warnings were issued:\n");
        let mut iwarn = 1;
        while let Some(message) = warnings.get_0c(&format!("Warning_{iwarn}"))? {
            writeln!(out, "\n- {message}").unwrap();
            iwarn += 1;
        }
    }
    Ok((out, 0))
}

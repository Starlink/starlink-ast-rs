// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A demonstration of reading STC metadata encoded in the STC-S linear
//! string format, and drawing it over a coordinate grid.
//!
//! This program reads an STC-S description from a text file, and a set of
//! 2-D spatial FITS-WCS headers from another text file. It then draws an
//! annotated coordinate grid covering the region described by the FITS
//! headers into an SVG file, and draws the outline of the spatial extent
//! of the STC-S description over the top of the grid.
//!
//!     cargo run -p starlink-ast --example stcschan_demo3 -- \
//!         crates/starlink-ast/tests/fixtures/programs/stcschan-demos/stcs-ex1.txt \
//!         crates/starlink-ast/tests/fixtures/wcsconv/inputs/tan-pv0.head \
//!         stcschan_demo3.svg
//!
//! The arguments are the path to the file holding the STC-S description,
//! the path to the file holding the FITS-WCS headers, and the SVG file to
//! draw into, `stcschan_demo3.svg` if none is given.

// C: src/stcschan-demo3.c, step for step. Its source function and the
// ChannelData that passes each file to it are the file source of the
// StcsChan and the header text handed to the FitsChan here, and its AST
// object context is Rust's ownership.
//
// C draws through PGPLOT on a device named on the command line, asking
// PGPLOT to list the devices when none is named; this program draws
// through SvgGrf into a file instead. `cpgwnad(0, 1, 0, 1)`, which makes
// graphics coordinates 0 to 1 span the largest square inside PGPLOT's
// default viewport, is SvgOptions::equal_aspect, so the graphics box
// `cpgqwin` then returns is (0, 0) to (1, 1).

use std::fmt::Write as _;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use starlink_ast::error::AstResult;
use starlink_ast::frames::{DynFrame, Frame, FrameRef, FrameSearch, FrameSet};
use starlink_ast::grf::{SvgGrf, SvgOptions};
use starlink_ast::mappings::UnitMap;
use starlink_ast::plot::{Draw, Plot, PlotElement};
use starlink_ast::regions::{BoxRegionBuilder, DynRegion, Overlap, Region};
use starlink_ast::{AnyObject, Channel, FitsChan, StcsChan};

/// The usage message, shown for `--help`.
pub const USAGE: &str = "\
Usage: stcschan_demo3 <stcs-file> <header-file> <svg-file>

   <stcs-file>: The path to a text file containing the STC-S
   description.

   <header-file>: The path to a text file containing a set of FITS-WCS
   headers.

   <svg-file>: The SVG file to draw into. If not supplied,
   stcschan_demo3.svg is used.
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
/// after anything that stops it before the drawing is done, as the C program
/// exits, and 0 otherwise.
///
/// # Errors
///
/// Passes on any error from reading the files, aligning the two
/// coordinate systems, drawing or writing the SVG file.
pub fn run(args: &[String]) -> AstResult<(String, i32)> {
    let mut out = String::new();

    // Check two files were given. Read the STC-S description, making a
    // Region; if this works, read the FITS headers, making a FrameSet.
    let [stcs_file, header_file, rest @ ..] = args else {
        out.push_str("Usage: stcschan_demo3 <stcs-file> <header-file> <svg-file>\n");
        return Ok((out, 1));
    };
    let Some(mut reg) = read_stcs(stcs_file, &mut out)? else {
        return Ok((out, 1));
    };
    let Some((mut fset, naxis1, naxis2)) = read_fits_headers(header_file, &mut out)? else {
        return Ok((out, 1));
    };

    // Find how to convert from the coordinate system of the FITS WCS to
    // that of the STC-S description. AST knows the conversions between the
    // standard celestial coordinate systems, and uses whichever is needed
    // to align the two. The FrameSet "align_fs" holds the FITS WCS
    // coordinate system, the STC-S spatial coordinate system and the
    // Mapping between them, and is None if they cannot be aligned.
    // Converting sets the base Frame of the FITS FrameSet to the Frame it
    // aligned with, so note the original base Frame and put it back
    // afterwards.
    let ibase = fset.base_index();
    let align_fs = reg.convert_to(&mut fset, &[])?;
    fset.set_base(FrameRef::Index(ibase))?;
    let Some(align_fs) = align_fs else {
        out.push_str("Could not align the FITS WCS with the spatial axes in the STC-S\n");
        return Ok((out, 1));
    };

    // Map the Region into the coordinate system of the FITS WCS. A
    // FrameSet is both a Frame and a Mapping, so "align_fs" is both the
    // Mapping here, as which it is the conversion from its base to its
    // current Frame, and the Frame, as which it is its current Frame.
    let wcsreg = reg.map_region(&align_fs, &align_fs)?;

    // To check whether the Region overlaps the FITS grid, make a Region
    // describing the grid: a Box with the bounds of the grid in pixel
    // coordinates, where the centre of the bottom left pixel is (1, 1), in
    // the pixel coordinate Frame (the base Frame of the FITS FrameSet).
    let bbox = [0.5, 0.5, f64::from(naxis1) + 0.5, f64::from(naxis2) + 0.5];
    let pixfrm = fset.frame(FrameRef::Base)?;
    let pixbox =
        BoxRegionBuilder::from_dyn_bounds(pixfrm.snapshot(), &bbox[..2], &bbox[2..])?.build()?;

    // Map the Box into the coordinate system of the FITS WCS. This fails
    // if the FITS WCS covers the entire sky, giving the corners of the
    // pixel grid invalid sky positions; the overlap test is then left out.
    match pixbox.map_region(&fset, &fset) {
        Err(e) => {
            // C's error handler reports the error on standard error before
            // the program clears the status and carries on.
            eprintln!("{e}");
            out.push_str("\nContinuing, but omitting overlap test...\n\n");
        }
        Ok(wcsbox) => {
            // Say whether the FITS grid overlaps the Region read from the
            // STC-S description.
            match wcsreg.overlap(wcsbox.as_ref())? {
                Overlap::None | Overlap::Negation => out.push_str(
                    "\nThere is no overlap between the FITS grid and the STC-S \
                     AstroCoordsArea\n\n",
                ),
                Overlap::SecondInside | Overlap::Same => out.push_str(
                    "\nThe FITS grid is completely contained within the STC-S \
                     AstroCoordsArea\n\n",
                ),
                _ => {}
            }
        }
    }

    // Open the graphics output, making graphics coordinates 0 to 1 span
    // the largest square inside its margins, which is the graphics box
    // for the Plot.
    let svg_file = rest.first().map_or("stcschan_demo3.svg", String::as_str);
    let file = File::create(Path::new(svg_file)).map_err(|e| {
        starlink_ast::error::AstError::new(
            starlink_ast::error::ErrorCode::Wrerr,
            format!("Cannot create the SVG file '{svg_file}': {e}"),
        )
    })?;
    let mut options = SvgOptions::default();
    options.equal_aspect = true;
    let mut grf = SvgGrf::new(BufWriter::new(file), options)?;
    let gbox = [0.0_f32, 0.0, 1.0, 1.0];

    // Create a Plot, a FrameSet whose base Frame is graphics coordinates
    // and which holds all the coordinate Frames and Mappings read from the
    // FITS headers, so that graphics can be drawn in any coordinate system.
    // The extent of the FITS array in pixel coordinates is mapped onto the
    // graphics box. Set a few graphics attributes to show the sort of thing
    // that can be done, and draw the annotated grid.
    let mut plot = Plot::new(&fset, gbox, bbox)?;
    plot.set_colour(PlotElement::Border, 2);
    plot.set_colour(PlotElement::Ticks, 2);
    plot.set_colour(PlotElement::Axes, 2);
    plot.set_grid(true);
    plot.set_colour(PlotElement::Grid, 3);
    plot.set_style(PlotElement::Grid, 4);
    plot.draw_grid(&mut grf)?;

    // Add the Region into the Plot as a new Frame, connected to the
    // current Frame (the FITS WCS Frame) by a UnitMap. A Region is also a
    // Mapping: it leaves positions inside it unchanged and makes those
    // outside it bad. So the border of the Plot, which outlines the areas
    // of its current Frame with valid positions, is now the outline of the
    // Region. Set the colour and line width of the border to emphasise it,
    // and draw it. The outline is drawn whatever the overlap.
    // C: the outline's condition is `1 || overlap_flag == 2 || ...`, true
    // in every case.
    let wcsreg: DynFrame = wcsreg;
    plot.add_frame(FrameRef::Current, Box::new(UnitMap::new(2)?), wcsreg)?;
    plot.set_colour(PlotElement::Border, 4);
    plot.set_width(PlotElement::Border, 8.0)?;
    plot.draw_border(&mut grf)?;

    grf.finish()?;
    Ok((out, 0))
}

/// Read a set of FITS-WCS headers from `file`, and convert them into a
/// FrameSet, returning it with the values of the NAXIS1 and NAXIS2
/// headers, or `None`, having said why in `out`, if anything goes wrong or
/// the WCS is not 2-dimensional.
///
/// # Errors
///
/// Passes on any error from reading the headers.
fn read_fits_headers(file: &str, out: &mut String) -> AstResult<Option<(FrameSet, i32, i32)>> {
    let Ok(text) = std::fs::read_to_string(file) else {
        writeln!(out, "Failed to open FITS header file '{file}'.").unwrap();
        return Ok(None);
    };

    // Create a FitsChan, the object that converts external FITS headers
    // into corresponding AST Objects, holding the headers, and read an
    // object from it. Check an object was read, and that it is a FrameSet
    // rather than some other class of object.
    let mut chan = FitsChan::from_header(&text)?;
    let result = match chan.read()? {
        None => {
            writeln!(
                out,
                "Failed to read an AST Object from FITS header file '{file}'."
            )
            .unwrap();
            return Ok(None);
        }
        Some(AnyObject::FrameSet(fset)) => fset,
        Some(object) => {
            writeln!(
                out,
                "Expected a FrameSet but read a {} from FITS header file '{file}'.",
                object.class_name()
            )
            .unwrap();
            return Ok(None);
        }
    };

    // Check the WCS is 2-dimensional, and get the grid dimensions.
    if Frame::naxes(&result) != 2 {
        out.push_str("The FITS WCS is not 2-dimensional.\n");
        return Ok(None);
    }
    let naxis1 = chan.get_fits_i(Some("NAXIS1"))?;
    if naxis1.is_none() {
        out.push_str("Keyword 'NAXIS1' not found in header\n");
    }
    let naxis2 = chan.get_fits_i(Some("NAXIS2"))?;
    if naxis2.is_none() {
        out.push_str("Keyword 'NAXIS2' not found in header\n");
    }
    Ok(naxis1.zip(naxis2).map(|(n1, n2)| (result, n1, n2)))
}

/// Read an STC-S description from `file`, and convert it into a Region,
/// returning it, or `None`, having said why in `out`, if anything goes
/// wrong.
///
/// # Errors
///
/// Passes on any error from reading the description.
fn read_stcs(file: &str, out: &mut String) -> AstResult<Option<DynRegion>> {
    // Create a StcsChan, the object that converts external STC-S
    // descriptions into corresponding AST Objects, reading from the file.
    let Ok(mut chan) = StcsChan::from_file(Path::new(file)) else {
        writeln!(out, "Failed to open STC-S descrption file '{file}'.").unwrap();
        return Ok(None);
    };

    // Reading from a StcsChan by default returns the AstroCoordsArea as a
    // Region. Setting the StcsArea, StcsCoords and StcsProps attributes
    // changes this: the AstroCoords can be returned as a PointList, and the
    // property values read from the STC-S text as a KeyMap. Take the
    // default here, reading the AstroCoordsArea.
    //
    // Check an object was read, and that it is a Region rather than some
    // other class of object.
    let result = match chan.read()? {
        None => {
            writeln!(
                out,
                "Failed to read an AST Object from STC-S description file '{file}'."
            )
            .unwrap();
            None
        }
        Some(object) if object.as_region().is_none() => {
            writeln!(
                out,
                "Expected a Region but read a {} from STC-S description file '{file}'.",
                object.class_name()
            )
            .unwrap();
            None
        }
        Some(object) => object.into_region(),
    };
    Ok(result)
}

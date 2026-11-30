// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A Plot3D's Native description: its Plot part's, then Norm, RootCorner,
//! which inner Plot labels each world axis and at which of its axes, the
//! base plane, the three inner Plots and the pixel Frame.
// C: plot3d.c Dump (:7587) and astLoadPlot3D_ (:8204), with the loader's
// checks of the axis labelling and the inner Plots (upstream de6e47a3).
//
// Dump writes Norm and RootCorner with their set flags, so that an unset
// value is a default a reader ignores, and the axis bookkeeping, the base
// plane and the three Plots always. The loader reads the Plot part as a
// Plot (with Plot's methods, not Plot3D's, since the inner Plots are not
// there yet), then this class's items, and refuses a labelling Plot or base
// plane that is not one of the three planes, a Plot axis index that is not
// 0 or 1, and an inner Plot that is missing or is not a 2-D Plot. It then
// sets again each Plot attribute the Plot part has set, which passes it on
// to the inner Plots as setting it on a Plot3D does.
//
// The graphics box is not in a dump, and C's loader leaves it as the memory
// it allocated held (c-library-quirks.md); the loader here recovers it from
// the inner Plots, as `graphics_box_of` describes.

use super::{Plane, Plot3D, RootCorner};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::chr_match;
use crate::mappings::Mapping;
use crate::plot::Plot;
use crate::serial::{AnyObject, Node, Serializable, any_object_from_node};

/// The letter of each world axis in an item name.
const AXIS_LETTERS: [char; 3] = ['X', 'Y', 'Z'];

/// C's error for a corrupt Plot3D dump.
fn corrupt(message: &str) -> AstError {
    AstError::new(
        ErrorCode::Lderr,
        format!("astLoad(Plot3D): Corrupt Plot3D {message}"),
    )
}

/// The inner Plot read from the item `key` of a dump, if there is one.
fn read_plot(node: &Node, key: &str) -> AstResult<Option<AnyObject>> {
    node.get_object(key).map(any_object_from_node).transpose()
}

/// The inner Plot of a plane: an object read from the dump that is a Plot
/// of two inputs and two outputs.
fn inner_plot(obj: Option<AnyObject>, plane: &str) -> AstResult<Plot> {
    match obj {
        Some(AnyObject::Plot(p))
            if Mapping::nin(p.as_ref()) == 2 && Mapping::nout(p.as_ref()) == 2 =>
        {
            Ok(*p)
        }
        _ => Err(corrupt(&format!("has a missing or invalid {plane} Plot."))),
    }
}

/// The two ends of a graphics axis of a Plot in the order its box was given
/// them, from the Plot's bounds and whether that axis was given reversed.
fn ends(lo: f64, hi: f64, reversed: bool) -> (f64, f64) {
    if reversed { (hi, lo) } else { (lo, hi) }
}

/// The graphics box `[x1, y1, z1, x2, y2, z2]` a Plot3D was built with,
/// from its XY and XZ Plots and its root corner.
///
/// The XY Plot was given the box `(x2, y1, x1, y2)` and the XZ Plot
/// `(x1, z1, x2, z2)` (`Plot3D::create_plots`). A Plot keeps each axis's
/// bounds in increasing order with a flag saying whether the axis was given
/// reversed, and a change of root corner mirrors a Plot only by toggling
/// its x flag: the XY Plot's for each change between a lower and an upper
/// z limit. Since the corner starts at the lower limit of every axis, the
/// XY Plot's x axis has been mirrored when the corner is at the upper z
/// limit, and the y axes of the two Plots never are.
// C: CreatePlots (plot3d.c:2514), astInitPlot_ (plot.c:30984), Mirror
// (plot.c:22982) and ChangeRootCorner (plot3d.c:1880).
fn graphics_box_of(xy: &Plot, xz: &Plot, corner: RootCorner) -> [f64; 6] {
    let [xlo, ylo, xhi, yhi] = xy.graphics_box();
    let [xrev, yrev] = xy.reversed();
    let mirrored = corner.bits() & 4 != 0;
    let (x2, x1) = ends(xlo, xhi, xrev != mirrored);
    let (y1, y2) = ends(ylo, yhi, yrev);
    let [_, zlo, _, zhi] = xz.graphics_box();
    let (z1, z2) = ends(zlo, zhi, xz.reversed()[1]);
    [x1, y1, z1, x2, y2, z2]
}

impl Serializable for Plot3D {
    fn class_name(&self) -> &'static str {
        "Plot3D"
    }

    fn to_node(&self) -> AstResult<Node> {
        // C: Plot's Dump, reading unset values through the Plot3D's getters.
        let mut node = self.plot.dump_node(self)?;
        node.class = "Plot3D".to_string();
        node.class_comment = Some("Provide facilities for 3D graphical output".to_string());
        node.push_isa(
            "Plot",
            Some("Provide facilities for 2D graphical output".to_string()),
        );

        for (axis, value) in self.norm.iter().enumerate() {
            // C: an unset component is written as its default, 1.0, which
            // is helpful as it is not bad.
            node.write_double(
                &format!("Norm{}", axis + 1),
                value.is_some(),
                true,
                value.unwrap_or(1.0),
                "Text plane normal vector",
            );
        }
        node.write_string(
            "RootCn",
            self.root_corner.is_some(),
            true,
            self.root_corner().letters(),
            "Corner where labelled axes meet",
        );

        for (k, (what, plot_comment, index_comment)) in [
            (
                "1",
                "Plot used to label the 3D",
                "Plot axis index used to label the 3D",
            ),
            (
                "2",
                "Other Plot touching the 3D",
                "Other Plot axis index touching the 3D",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            for (axis, letter) in AXIS_LETTERS.iter().enumerate() {
                node.write_int(
                    &format!("AxPl{letter}{what}"),
                    true,
                    true,
                    i64::from(self.axis_plot[k][axis]),
                    &format!("{plot_comment} {letter} axis"),
                );
            }
            for (axis, letter) in AXIS_LETTERS.iter().enumerate() {
                node.write_int(
                    &format!("AxIn{letter}{what}"),
                    true,
                    true,
                    i64::from(self.axis_index[k][axis]),
                    &format!("{index_comment} {letter} axis"),
                );
            }
        }
        node.write_int(
            "BasePl",
            true,
            true,
            i64::from(self.base_plot),
            "Plot spanning two connected 3D axes",
        );
        for (key, plot, comment) in [
            ("PlotXY", &self.plot_xy, "Plot describing the XY plane"),
            ("PlotXZ", &self.plot_xz, "Plot describing the XZ plane"),
            ("PlotYZ", &self.plot_yz, "Plot describing the YZ plane"),
        ] {
            node.push_object(key, Serializable::to_node(plot)?, Some(comment.to_string()));
        }
        node.write_int(
            "PixFrm",
            true,
            false,
            self.pix_frame as i64,
            "Index of original base Frame",
        );
        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        let plot = Plot::from_node(node)?;
        let node = &node.section("Plot3D");

        let mut norm = [None; 3];
        for (axis, value) in norm.iter_mut().enumerate() {
            let v = node.get_double(&format!("norm{}", axis + 1), BAD_VALUE);
            *value = (v != BAD_VALUE).then_some(v);
        }

        let text = node.get_string("rootcn", " ");
        let root_corner = if text == " " {
            None
        } else {
            // C: RootCornerInt, which compares with astChrMatch, ignoring
            // case and white space after either string.
            let corner = (0..8)
                .filter_map(RootCorner::from_bits)
                .find(|c| chr_match(&text, c.letters()));
            match corner {
                Some(c) => Some(c),
                None => {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        format!(
                            "astRead(Plot3D): Corrupt Plot3D contains invalid RootCorner \
                             attribute value ({text})."
                        ),
                    ));
                }
            }
        };

        // C reads each into an int, with -1 when it is absent.
        let read = |key: String| node.get_int(&key, -1) as i32;
        let mut axis_plot = [[0; 3]; 2];
        let mut axis_index = [[0; 3]; 2];
        for k in 0..2 {
            for (axis, letter) in AXIS_LETTERS.iter().enumerate() {
                axis_plot[k][axis] = read(format!("axpl{letter}{}", k + 1));
            }
            for (axis, letter) in AXIS_LETTERS.iter().enumerate() {
                axis_index[k][axis] = read(format!("axin{letter}{}", k + 1));
            }
        }
        let base_plot = read("basepl".to_string());

        let is_plane = |code: i32| Plane::from_code(code).is_some();
        let is_index = |index: i32| (0..=1).contains(&index);
        for axis in 0..3 {
            if !is_plane(axis_plot[0][axis]) || !is_plane(axis_plot[1][axis]) {
                return Err(corrupt(&format!(
                    "specifies an invalid Plot for labelling 3D axis {}.",
                    axis + 1
                )));
            }
            if !is_index(axis_index[0][axis]) || !is_index(axis_index[1][axis]) {
                return Err(corrupt(&format!(
                    "specifies an invalid Plot axis index for labelling 3D axis {}.",
                    axis + 1
                )));
            }
        }
        if !is_plane(base_plot) {
            return Err(corrupt("specifies an invalid base Plot."));
        }

        // C reads the three Plots and then checks each.
        let xy = read_plot(node, "plotxy")?;
        let xz = read_plot(node, "plotxz")?;
        let yz = read_plot(node, "plotyz")?;
        let mut plot_xy = inner_plot(xy, "XY")?;
        let mut plot_xz = inner_plot(xz, "XZ")?;
        let mut plot_yz = inner_plot(yz, "YZ")?;

        // C: AST__NOFRAME when absent. C does not check the index, which
        // nothing C writes leaves outside the Plot3D's Frames; the port keeps
        // it as an index and refuses one that names no Frame, with the
        // message the check proposed upstream would give
        // (c-library-quirks.md).
        let pix = node.get_int("pixfrm", -99);
        let nframe = plot.frameset().nframe();
        let pix_frame = usize::try_from(pix)
            .ok()
            .filter(|i| (1..=nframe).contains(i))
            .ok_or_else(|| corrupt(&format!("specifies an invalid pixel Frame index ({pix}).")))?;

        // C: Set3DGrf, which registers the Plot3D's graphics functions on
        // each inner Plot and sets its Grf attribute. The port's per-face
        // graphics adapter needs no registration.
        for p in [&mut plot_xy, &mut plot_xz, &mut plot_yz] {
            p.set_grf(true);
        }

        let gbox = graphics_box_of(&plot_xy, &plot_xz, root_corner.unwrap_or(RootCorner::LLL));
        let mut new = Plot3D {
            plot,
            plot_xy,
            plot_xz,
            plot_yz,
            pix_frame,
            base_plot,
            axis_plot,
            axis_index,
            root_corner,
            norm,
            gbox,
            defer_update: false,
        };
        new.copy_plot_attrs()?;
        Ok(new)
    }
}

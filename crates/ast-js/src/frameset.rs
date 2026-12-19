// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! FrameSet helpers: frame and axis numbers as JavaScript gives them, the
//! Frame of an alternate description, and one Frame's attributes read and set
//! in place.

use std::any::Any;

use starlink_ast::attributes::Attributes;
use starlink_ast::classes::frame_class_name;
use starlink_ast::error::{AstError, ErrorCode};
use starlink_ast::frames::{Frame, FrameRef, FrameSet};
use starlink_ast::mappings::Mapping;

use crate::fault::{Fault, Outcome};
use crate::objects::{is_a, javascript_number};

/// A frame as JavaScript names it: a number, or `"base"` or `"current"`.
#[derive(Clone, Copy, Debug)]
pub enum Which<'a> {
    /// A frame index, 1-based.
    Number(f64),
    /// `"base"` or `"current"`.
    Name(&'a str),
}

/// `x` as an index from 1 to `max`, if it is a whole number in that range.
fn whole_in_range(x: f64, max: usize) -> Option<usize> {
    (x.fract() == 0.0 && x >= 1.0 && x <= max as f64).then_some(x as usize)
}

/// The frame `which` names in `frameset`.
///
/// A number must be a whole number from 1 to the number of Frames, and a name
/// exactly `"base"` or `"current"`; anything else is a [`Fault::Range`],
/// never a frame reached by truncation.
pub fn frame_ref(frameset: &FrameSet, which: Which<'_>) -> Outcome<FrameRef> {
    let nframe = frameset.nframe();
    let wanted = || format!("a whole number from 1 to {nframe}, \"base\" or \"current\"");
    match which {
        Which::Number(x) => whole_in_range(x, nframe)
            .map(FrameRef::Index)
            .ok_or_else(|| {
                Fault::Range(format!(
                    "frame {} is not a frame of this FrameSet: give {}",
                    javascript_number(x),
                    wanted()
                ))
            }),
        Which::Name("base") => Ok(FrameRef::Base),
        Which::Name("current") => Ok(FrameRef::Current),
        Which::Name(name) => Err(Fault::Range(format!(
            "\"{name}\" does not name a frame: give {}",
            wanted()
        ))),
    }
}

/// `axis` as an axis of `naxes`, 1-based: a whole number from 1 to `naxes`,
/// or a [`Fault::Range`].
pub fn axis(naxes: usize, axis: f64) -> Outcome<usize> {
    whole_in_range(axis, naxes).ok_or_else(|| {
        Fault::Range(format!(
            "axis {} is not an axis: give a whole number from 1 to {naxes}",
            javascript_number(axis)
        ))
    })
}

/// The index of the first Frame, in index order, whose `Ident` is `ident`.
///
/// The comparison is exact, with no trimming. A FitsChan read gives the
/// Frame of the primary WCS description the Ident `" "` (one space) and the
/// Frame of alternate description `A` the Ident `"A"`, so `" "` finds the
/// primary description.
pub fn find_ident(frameset: &FrameSet, ident: &str) -> Option<usize> {
    (1..=frameset.nframe()).find(|&i| {
        frameset
            .frame(FrameRef::Index(i))
            .is_ok_and(|frame| frame.ident() == ident)
    })
}

/// The value of attribute `name` of the Frame `which`, read where it lies in
/// the FrameSet; nothing changes.
pub fn frame_attr(frameset: &mut FrameSet, which: FrameRef, name: &str) -> Outcome<String> {
    Ok(frameset.frame_mut(which)?.get_attribute(name)?)
}

/// Whether the Frame `which` is of class `class` or descends from it; a
/// `class` that is no AST class is a [`Fault::Range`].
pub fn frame_is_a(frameset: &FrameSet, which: FrameRef, class: &str) -> Outcome<bool> {
    is_a(frame_class_name(frameset.frame(which)?), class)
}

/// Apply `settings` to the Frame `which` as the FrameSet's current Frame,
/// then restore the current Frame, or leave it unset if it was.
///
/// The settings act as they would on the current Frame, so a setting that
/// changes what the Frame's coordinates mean (`System`) remaps it. The
/// current Frame is restored whether or not the settings succeed, and their
/// error is the one returned.
pub fn set_frame_attributes(
    frameset: &mut FrameSet,
    which: FrameRef,
    settings: &str,
) -> Outcome<()> {
    let current = frameset.current_index();
    let current_set = frameset.test_current();
    frameset.set_current(which)?;
    let applied = frameset.set_attributes(settings);
    let restored = if current_set {
        frameset.set_current(FrameRef::Index(current))
    } else {
        frameset.clear_current();
        Ok(())
    };
    applied?;
    restored?;
    Ok(())
}

/// Add `frame` to `frameset`, joined to the Frame `anchor` by `map`.
///
/// A FrameSet given as the Frame is merged, all its Frames added, as C's
/// `astAddFrame` merges one.
pub fn add_frame(
    frameset: &mut FrameSet,
    anchor: FrameRef,
    map: Box<dyn Mapping>,
    frame: Box<dyn Frame>,
) -> Outcome<()> {
    if (*frame).as_any().is::<FrameSet>() {
        let any: Box<dyn Any> = frame;
        let other = any.downcast::<FrameSet>().expect("tested to be a FrameSet");
        frameset.add_frameset(anchor, map, *other)?;
    } else if let Some(other) = frame.as_frameset() {
        frameset.add_frameset(anchor, map, other.clone())?;
    } else {
        frameset.add_frame(anchor, map, frame)?;
    }
    Ok(())
}

/// A copy of `frameset` with every Mapping between its Frames simplified, as
/// simplifying a FrameSet gives.
pub fn simplify(frameset: &FrameSet) -> Outcome<FrameSet> {
    let simplified: Box<dyn Any> = (frameset as &dyn Mapping).simplify()?;
    simplified.downcast::<FrameSet>().map(|f| *f).map_err(|_| {
        Fault::Ast(AstError::new(
            ErrorCode::Inter,
            "simplifying a FrameSet gave an object of another class",
        ))
    })
}

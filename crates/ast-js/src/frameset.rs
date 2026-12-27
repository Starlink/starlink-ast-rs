// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! FrameSet helpers: frame and axis numbers as JavaScript gives them, the
//! Frame of an alternate description, and one Frame's attributes read and set
//! in place, for a FrameSet, a Plot and a Plot3D alike.

use std::any::Any;

use starlink_ast::attributes::Attributes;
use starlink_ast::classes::frame_class_name;
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::frames::{Frame, FrameRef, FrameSet};
use starlink_ast::mappings::Mapping;
use starlink_ast::plot::Plot;
use starlink_ast::plot3d::Plot3D;

use crate::fault::{Fault, Outcome};
use crate::objects::{is_a, javascript_number};

/// The FrameSet operations of the classes JavaScript holds as FrameSets: a
/// FrameSet, a Plot and a Plot3D.
///
/// Each goes through the class's own method where it has one, so a Plot
/// keeps its clipping region on its Frame when a Frame before it is removed,
/// and a Plot3D brings its inner Plots up to date whenever its current Frame
/// changes, as the C library's overrides of these methods do.
pub trait FrameSetOps: Frame {
    /// The FrameSet the object is.
    fn frameset(&self) -> &FrameSet;
    /// Select the base Frame.
    fn set_base(&mut self, which: FrameRef) -> AstResult<()>;
    /// Select the current Frame.
    fn set_current(&mut self, which: FrameRef) -> AstResult<()>;
    /// Clear the Current attribute, so that the last Frame is current.
    fn clear_current(&mut self) -> AstResult<()>;
    /// Add `frame`, joined to the Frame `anchor` by `map`.
    fn add_frame(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        frame: Box<dyn Frame>,
    ) -> AstResult<()>;
    /// Merge the Frames of `other`, its current Frame joined to the Frame
    /// `anchor` by `map`.
    fn add_frameset(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        other: FrameSet,
    ) -> AstResult<()>;
    /// Remove a Frame.
    fn remove_frame(&mut self, which: FrameRef) -> AstResult<()>;
    /// Move a Frame to the end of `map` from where it was.
    fn remap_frame(&mut self, which: FrameRef, map: Box<dyn Mapping>) -> AstResult<()>;
}

impl FrameSetOps for FrameSet {
    fn frameset(&self) -> &FrameSet {
        self
    }
    fn set_base(&mut self, which: FrameRef) -> AstResult<()> {
        FrameSet::set_base(self, which)
    }
    fn set_current(&mut self, which: FrameRef) -> AstResult<()> {
        FrameSet::set_current(self, which)
    }
    fn clear_current(&mut self) -> AstResult<()> {
        FrameSet::clear_current(self);
        Ok(())
    }
    fn add_frame(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        frame: Box<dyn Frame>,
    ) -> AstResult<()> {
        FrameSet::add_frame(self, anchor, map, frame)
    }
    fn add_frameset(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        other: FrameSet,
    ) -> AstResult<()> {
        FrameSet::add_frameset(self, anchor, map, other)
    }
    fn remove_frame(&mut self, which: FrameRef) -> AstResult<()> {
        FrameSet::remove_frame(self, which)
    }
    fn remap_frame(&mut self, which: FrameRef, map: Box<dyn Mapping>) -> AstResult<()> {
        FrameSet::remap_frame(self, which, map)
    }
}

// The C library's Plot overrides only RemoveFrame of these; selecting,
// clearing and remapping are the FrameSet's.
impl FrameSetOps for Plot {
    fn frameset(&self) -> &FrameSet {
        Plot::frameset(self)
    }
    fn set_base(&mut self, which: FrameRef) -> AstResult<()> {
        Plot::set_base(self, which)
    }
    fn set_current(&mut self, which: FrameRef) -> AstResult<()> {
        Plot::set_current(self, which)
    }
    fn clear_current(&mut self) -> AstResult<()> {
        self.frameset_mut().clear_current();
        Ok(())
    }
    fn add_frame(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        frame: Box<dyn Frame>,
    ) -> AstResult<()> {
        Plot::add_frame(self, anchor, map, frame)
    }
    fn add_frameset(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        other: FrameSet,
    ) -> AstResult<()> {
        Plot::add_frameset(self, anchor, map, other)
    }
    fn remove_frame(&mut self, which: FrameRef) -> AstResult<()> {
        Plot::remove_frame(self, which)
    }
    fn remap_frame(&mut self, which: FrameRef, map: Box<dyn Mapping>) -> AstResult<()> {
        self.frameset_mut().remap_frame(which, map)
    }
}

impl FrameSetOps for Plot3D {
    fn frameset(&self) -> &FrameSet {
        Plot3D::frameset(self)
    }
    fn set_base(&mut self, which: FrameRef) -> AstResult<()> {
        Plot3D::set_base(self, which)
    }
    fn set_current(&mut self, which: FrameRef) -> AstResult<()> {
        Plot3D::set_current(self, which)
    }
    fn clear_current(&mut self) -> AstResult<()> {
        Plot3D::clear_current(self)
    }
    fn add_frame(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        frame: Box<dyn Frame>,
    ) -> AstResult<()> {
        Plot3D::add_frame(self, anchor, map, frame)
    }
    fn add_frameset(
        &mut self,
        anchor: FrameRef,
        map: Box<dyn Mapping>,
        other: FrameSet,
    ) -> AstResult<()> {
        Plot3D::add_frameset(self, anchor, map, other)
    }
    fn remove_frame(&mut self, which: FrameRef) -> AstResult<()> {
        Plot3D::remove_frame(self, which)
    }
    fn remap_frame(&mut self, which: FrameRef, map: Box<dyn Mapping>) -> AstResult<()> {
        Plot3D::remap_frame(self, which, map)
    }
}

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

/// The value of attribute `name` of the Frame `which`, read without making it
/// current; nothing changes.
pub fn frame_attr(target: &impl FrameSetOps, which: FrameRef, name: &str) -> Outcome<String> {
    // Reading an attribute takes the object mutably, since some objects work
    // to give a value (a FitsChan reads its cards), and a Plot3D lends none
    // of its Frames mutably. A Frame's value depends only on the Frame, so
    // its copy gives the same.
    let mut frame = target.frameset().frame(which)?.snapshot();
    Ok(frame.get_attribute(name)?)
}

/// Whether the Frame `which` is of class `class` or descends from it; a
/// `class` that is no AST class is a [`Fault::Range`].
pub fn frame_is_a(target: &impl FrameSetOps, which: FrameRef, class: &str) -> Outcome<bool> {
    is_a(frame_class_name(target.frameset().frame(which)?), class)
}

/// Apply `settings` to the Frame `which` as the FrameSet's current Frame,
/// then restore the current Frame, or leave it unset if it was.
///
/// The settings act as they would on the current Frame, so a setting that
/// changes what the Frame's coordinates mean (`System`) remaps it. The
/// current Frame is restored whether or not the settings succeed, and their
/// error is the one returned.
pub fn set_frame_attributes(
    target: &mut impl FrameSetOps,
    which: FrameRef,
    settings: &str,
) -> Outcome<()> {
    let current = target.frameset().current_index();
    let current_set = target.frameset().test_current();
    target.set_current(which)?;
    let applied = target.set_attributes(settings);
    let restored = if current_set {
        target.set_current(FrameRef::Index(current))
    } else {
        target.clear_current()
    };
    applied?;
    restored?;
    Ok(())
}

/// Add `frame` to `target`, joined to the Frame `anchor` by `map`.
///
/// A FrameSet given as the Frame is merged, all its Frames added, as C's
/// `astAddFrame` merges one.
pub fn add_frame(
    target: &mut impl FrameSetOps,
    anchor: FrameRef,
    map: Box<dyn Mapping>,
    frame: Box<dyn Frame>,
) -> Outcome<()> {
    if (*frame).as_any().is::<FrameSet>() {
        let any: Box<dyn Any> = frame;
        let other = any.downcast::<FrameSet>().expect("tested to be a FrameSet");
        target.add_frameset(anchor, map, *other)?;
    } else if let Some(other) = frame.as_frameset() {
        target.add_frameset(anchor, map, other.clone())?;
    } else {
        target.add_frame(anchor, map, frame)?;
    }
    Ok(())
}

/// A copy of `object`, a FrameSet, Plot or Plot3D, with every Mapping between
/// its Frames simplified, as simplifying it gives: an object of its class.
pub fn simplify<T: FrameSetOps + Mapping + 'static>(object: &T) -> Outcome<T> {
    let simplified: Box<dyn Any> = (object as &dyn Mapping).simplify()?;
    simplified.downcast::<T>().map(|f| *f).map_err(|_| {
        Fault::Ast(AstError::new(
            ErrorCode::Inter,
            format!(
                "simplifying a {} gave an object of another class",
                frame_class_name(object)
            ),
        ))
    })
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The spectral Frame inside a FluxFrame or a SpecFluxFrame: a SpecFrame or
//! a DSBSpecFrame.

use crate::error::AstResult;
use crate::frames::{DSBSpecFrame, DynFrame, Frame, FrameRef, SpecFrame, SpecSystem};
use crate::mappings::DynMapping;
use crate::serial::{Node, Serializable};

/// A [`SpecFrame`] or a [`DSBSpecFrame`], where either can be used.
///
/// A DSBSpecFrame is a SpecFrame that also describes the sidebands of a
/// dual sideband instrument, so a [`FluxFrame`](crate::frames::FluxFrame) or
/// a [`SpecFluxFrame`](crate::frames::SpecFluxFrame) can hold either.
/// The methods that take one accept both classes directly, as each converts
/// into a `SpectralFrame`.
///
/// # Examples
///
/// ```
/// use starlink_ast::frames::{DSBSpecFrame, FluxFrame, FluxSystem, SpecFrame, SpecSystem};
///
/// let mut flux = FluxFrame::new(FluxSystem::FluxDen);
/// flux.set_spec_frame(SpecFrame::new(SpecSystem::Freq));
/// assert!(flux.dsb_spec_frame().is_none());
/// flux.set_spec_frame(DSBSpecFrame::new(SpecSystem::Freq));
/// assert!(flux.dsb_spec_frame().is_some());
/// ```
// In C a DSBSpecFrame is a subclass of SpecFrame, so a function that takes
// an AstSpecFrame takes one.
#[derive(Debug, Clone)]
pub enum SpectralFrame {
    /// A SpecFrame.
    Spec(SpecFrame),
    /// A DSBSpecFrame.
    Dsb(DSBSpecFrame),
}

impl From<SpecFrame> for SpectralFrame {
    fn from(frame: SpecFrame) -> Self {
        Self::Spec(frame)
    }
}

impl From<DSBSpecFrame> for SpectralFrame {
    fn from(frame: DSBSpecFrame) -> Self {
        Self::Dsb(frame)
    }
}

impl SpectralFrame {
    /// The SpecFrame, which for a DSBSpecFrame is the
    /// [part](DSBSpecFrame::spec) that describes everything but the
    /// sidebands.
    pub fn spec(&self) -> &SpecFrame {
        match self {
            Self::Spec(frame) => frame,
            Self::Dsb(frame) => frame.spec(),
        }
    }

    /// The SpecFrame that [`spec`](SpectralFrame::spec) gives, to change.
    pub fn spec_mut(&mut self) -> &mut SpecFrame {
        match self {
            Self::Spec(frame) => frame,
            Self::Dsb(frame) => frame.spec_mut(),
        }
    }

    /// The DSBSpecFrame, if this is one.
    pub fn dsb(&self) -> Option<&DSBSpecFrame> {
        match self {
            Self::Spec(_) => None,
            Self::Dsb(frame) => Some(frame),
        }
    }

    /// The DSBSpecFrame, if this is one, to change.
    pub fn dsb_mut(&mut self) -> Option<&mut DSBSpecFrame> {
        match self {
            Self::Spec(_) => None,
            Self::Dsb(frame) => Some(frame),
        }
    }

    /// A copy of `frame`, if it is a SpecFrame or a DSBSpecFrame.
    pub(crate) fn from_frame(frame: &dyn Frame) -> Option<Self> {
        let any = frame.as_any();
        if let Some(frame) = any.downcast_ref::<DSBSpecFrame>() {
            return Some(Self::Dsb(frame.clone()));
        }
        any.downcast_ref::<SpecFrame>()
            .map(|frame| Self::Spec(frame.clone()))
    }

    /// The Frame, as the class it is.
    pub(crate) fn as_frame(&self) -> &dyn Frame {
        match self {
            Self::Spec(frame) => frame,
            Self::Dsb(frame) => frame,
        }
    }

    /// The Frame, as the class it is, to change.
    pub(crate) fn as_frame_mut(&mut self) -> &mut dyn Frame {
        match self {
            Self::Spec(frame) => frame,
            Self::Dsb(frame) => frame,
        }
    }

    /// The Frame, as the class it is, in a box of its own.
    pub(crate) fn to_frame(&self) -> DynFrame {
        self.as_frame().snapshot()
    }

    /// The Frame's dump.
    pub(crate) fn to_node(&self) -> AstResult<Node> {
        match self {
            Self::Spec(frame) => Serializable::to_node(frame),
            Self::Dsb(frame) => Serializable::to_node(frame),
        }
    }

    /// A copy that gives positions in `system` with the units `unit`.
    pub(crate) fn standardized(&self, system: SpecSystem, unit: &str) -> AstResult<Self> {
        let mut frame = self.clone();
        frame.spec_mut().set_system(system)?;
        frame.as_frame_mut().set_unit(1, unit)?;
        Ok(frame)
    }

    /// The Mapping that converts positions in this Frame to positions in
    /// `other`, or `None` if they do not convert, as when they differ in
    /// Domain.
    pub(crate) fn mapping_to(&self, other: &Self) -> AstResult<Option<DynMapping>> {
        super::find_frame::convert(self.as_frame(), other.as_frame(), &[])?
            .map(|fs| fs.mapping(FrameRef::Base, FrameRef::Current))
            .transpose()
    }
}

// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attribute of a FluxFrame: SpecVal.
// C: fluxframe.c SetAttrib, GetAttrib, TestAttrib and ClearAttrib, whose
// parent is Frame. The class has no axis shortcuts of its own: the Frame
// class adds the "(1)" that an axis attribute of a one-axis Frame may omit.

use super::frame::{FrameClass, frame_clear, frame_get, frame_set, frame_test};
use super::{double_value, fmt_double};
use crate::constants::BAD_VALUE;
use crate::error::AstResult;
use crate::frames::{FluxFrame, FluxSystem};

impl FrameClass for FluxFrame {
    fn clear_unit_method(&self) -> &'static str {
        "astClearUnit"
    }
    fn set_system_text(&mut self, text: &str) -> AstResult<bool> {
        match FluxSystem::parse(text) {
            Some(sys) => self.set_system(sys).map(|()| true),
            None => Ok(false),
        }
    }
    fn set_align_system_text(&mut self, text: &str) -> AstResult<bool> {
        Ok(FluxSystem::parse(text)
            .map(|sys| self.set_align_system(sys))
            .is_some())
    }
    fn system_text(&self) -> AstResult<String> {
        Ok(self.system()?.as_str().to_string())
    }
    fn align_system_text(&self) -> AstResult<String> {
        Ok(self.align_system().as_str().to_string())
    }
    fn test_system_attr(&self) -> bool {
        self.test_system()
    }
    fn test_align_system_attr(&self) -> bool {
        self.test_align_system()
    }
    fn clear_system_attr(&mut self) -> AstResult<()> {
        self.clear_system()
    }
    fn clear_align_system_attr(&mut self) -> AstResult<()> {
        self.clear_align_system();
        Ok(())
    }
}

/// FluxFrame's `SetAttrib`.
pub(crate) fn fluxframe_set(frame: &mut FluxFrame, setting: &str) -> AstResult<()> {
    match double_value(setting, "specval") {
        Some(value) => {
            frame.set_spec_val(value);
            Ok(())
        }
        None => frame_set(frame, setting),
    }
}

/// FluxFrame's `GetAttrib`.
pub(crate) fn fluxframe_get(frame: &FluxFrame, name: &str) -> AstResult<String> {
    if name != "specval" {
        return frame_get(frame, name);
    }
    let value = frame.spec_val();
    Ok(if value == BAD_VALUE {
        "<bad>".to_string()
    } else {
        fmt_double(value)
    })
}

/// FluxFrame's `TestAttrib`.
pub(crate) fn fluxframe_test(frame: &FluxFrame, name: &str) -> AstResult<bool> {
    if name == "specval" {
        Ok(frame.test_spec_val())
    } else {
        frame_test(frame, name)
    }
}

/// FluxFrame's `ClearAttrib`.
pub(crate) fn fluxframe_clear(frame: &mut FluxFrame, name: &str) -> AstResult<()> {
    if name == "specval" {
        frame.clear_spec_val();
        Ok(())
    } else {
        frame_clear(frame, name)
    }
}

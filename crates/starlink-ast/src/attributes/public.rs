// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The public face of attribute strings.

use super::channel::{fitschan_clear, fitschan_get, fitschan_set, fitschan_test};
use super::{
    blank_get, normalise_name, split_names, split_setting_c, split_settings, strip_escapes,
};
use crate::error::AstResult;
use crate::fitschan::FitsChan;
use crate::frames::Frame;
use crate::mappings::Mapping;

/// Set, get, test and clear an object's attributes by name, from strings.
///
/// The names, the syntax and the values are those of the AST documentation's
/// attribute reference, and the results and error messages are the C
/// library's: a program that takes attribute settings as text can pass them
/// straight through.
/// Names are not case sensitive and may contain white space.
///
/// A few errors have no C counterpart: the not-yet-supported error for a
/// class whose attributes cannot be reached yet; a get of `Nobject`,
/// `ObjSize` or `RefCount`, which count the C library's handles and memory;
/// setting or clearing `Invert` or `Report` on a Frame that is not a
/// `FrameSet` or `Plot`, which stores no Mapping flags here; and setting or
/// clearing `UseDefs` on a Mapping that is not a Frame or a Region, which
/// stores none here and which no Mapping reads.
///
/// Values may hold any Unicode text, such as accented labels and titles;
/// the C library, written before Unicode, handles them byte by byte.
///
/// It is implemented for `Plot`, `Plot3D`, `FrameSet` and every Frame,
/// including a `dyn Frame`, for a `dyn Mapping`, and for `FitsChan`.
/// The classes whose attributes can be reached are listed in the
/// [module documentation](crate::attributes); on any other the methods fail with
/// [`ErrorCode::Badat`](crate::error::ErrorCode::Badat).
/// An attribute reached through an object that holds another (a Frame
/// attribute set on a `FrameSet` or a `Plot`) behaves as it does through the
/// typed setters, so a `FrameSet` keeps its Mappings consistent.
///
/// ```
/// use starlink_ast::attributes::Attributes;
/// use starlink_ast::frames::BasicFrameBuilder;
///
/// let mut frame = BasicFrameBuilder::new(2).build()?;
/// frame.set_attributes("Ident=detector, UseDefs=0")?;
/// assert_eq!(frame.get_attribute("Ident")?, "detector");
/// assert!(frame.test_attribute("UseDefs")?);
/// frame.clear_attributes("Ident, UseDefs")?;
/// assert!(!frame.test_attribute("Ident")?);
/// # Ok::<(), starlink_ast::error::AstError>(())
/// ```
pub trait Attributes {
    /// Apply a comma-separated list of `name=value` settings, in order.
    ///
    /// A comma separates settings only when the string holds more than one
    /// `=`, so `"Title=a,b"` sets one value; a value in double quotes keeps
    /// its commas in any string.
    /// A value is taken as written after the `=`, including white space.
    /// The settings before one that fails stay applied, and those after it
    /// are not applied.
    ///
    /// The C library takes its string as a `printf` format; this takes it
    /// as text, so a `%` is an ordinary character.
    ///
    /// # Errors
    ///
    /// The C library's error for the first setting that fails: a name the
    /// object does not have, a read-only attribute, or a value the
    /// attribute does not accept.
    #[doc(alias = "astSet")]
    fn set_attributes(&mut self, settings: &str) -> AstResult<()>;

    /// Set one attribute to a value given as text.
    ///
    /// The value's commas are part of it, whatever else it contains.
    ///
    /// # Errors
    ///
    /// As [`set_attributes`](Self::set_attributes).
    #[doc(alias = "astSet")]
    fn set_attribute(&mut self, name: &str, value: &str) -> AstResult<()>;

    /// The value of an attribute as text: a number in decimal, with enough
    /// digits to read back exactly, and a flag as `0` or `1`.
    ///
    /// The value of an attribute that is not set is its default.
    /// Graphical escape sequences are removed from the value, as the C
    /// library removes them; a value that has any is then cut to its first
    /// 50 bytes, as C cuts it, before any character that would not fit
    /// whole.
    ///
    /// It takes the object mutably because some attributes are found by
    /// working on it: a `FitsChan`'s gets read its cards.
    ///
    /// # Errors
    ///
    /// A blank name, a name the object does not have, or the failure of
    /// the work the value needs.
    #[doc(alias = "astGet")]
    fn get_attribute(&mut self, name: &str) -> AstResult<String>;

    /// Whether an attribute has been set, and not cleared since.
    /// A read-only attribute is never set.
    ///
    /// # Errors
    ///
    /// A name the object does not have.
    #[doc(alias = "astTest")]
    fn test_attribute(&self, name: &str) -> AstResult<bool>;

    /// Clear each attribute of a comma-separated list of names, so that it
    /// takes its default value again.
    /// Clearing an attribute that is not set does nothing.
    ///
    /// # Errors
    ///
    /// The C library's error for the first name that fails: a name the
    /// object does not have, or a read-only attribute.
    #[doc(alias = "astClear")]
    fn clear_attributes(&mut self, names: &str) -> AstResult<()>;

    /// Whether the object has an attribute of this name: whether
    /// [`get_attribute`](Self::get_attribute) gives it a value.
    ///
    /// A blank name, a misspelled one and one that names an attribute of
    /// another class are all `false`, as is a per-axis attribute the axis
    /// does not have, such as `IsLatAxis(1)` on a Frame that is not a sky
    /// Frame.
    /// Since the answer is a get, it does the work a get does: a
    /// `FitsChan`'s reads its cards.
    #[doc(alias = "astHasAttribute")]
    fn has_attribute(&mut self, name: &str) -> bool {
        // C: astHasAttribute is astGet with error reporting off.
        self.get_attribute(name).is_ok()
    }
}

impl<T: Frame + ?Sized> Attributes for T {
    fn set_attributes(&mut self, settings: &str) -> AstResult<()> {
        self.attr_vset(&split_settings(settings), settings)
    }

    fn set_attribute(&mut self, name: &str, value: &str) -> AstResult<()> {
        let (assignments, text) = split_setting_c(name, value);
        self.attr_vset(&assignments, &text)
    }

    fn get_attribute(&mut self, name: &str) -> AstResult<String> {
        let name = normalise_name(name);
        if name.is_empty() {
            return Err(blank_get(self.attr_class()));
        }
        Ok(strip_escapes(&self.attr_get(&name)?))
    }

    fn test_attribute(&self, name: &str) -> AstResult<bool> {
        self.attr_test(&normalise_name(name))
    }

    fn clear_attributes(&mut self, names: &str) -> AstResult<()> {
        self.attr_clear_list(names)
    }
}

/// A Mapping held as a `dyn Mapping`: a FrameSet, a Plot or a CmpFrame
/// keeps its Frame attributes and a FrameSet its integrity, as through a
/// `dyn Frame`.
impl Attributes for dyn Mapping {
    fn set_attributes(&mut self, settings: &str) -> AstResult<()> {
        self.map_attr_vset(&split_settings(settings), settings)
    }

    fn set_attribute(&mut self, name: &str, value: &str) -> AstResult<()> {
        let (assignments, text) = split_setting_c(name, value);
        self.map_attr_vset(&assignments, &text)
    }

    fn get_attribute(&mut self, name: &str) -> AstResult<String> {
        let name = normalise_name(name);
        if name.is_empty() {
            return Err(blank_get(crate::serial::mapping_class_name(self)));
        }
        Ok(strip_escapes(&self.map_attr_get(&name)?))
    }

    fn test_attribute(&self, name: &str) -> AstResult<bool> {
        self.map_attr_test(&normalise_name(name))
    }

    fn clear_attributes(&mut self, names: &str) -> AstResult<()> {
        self.map_attr_clear_list(names)
    }
}

impl Attributes for FitsChan {
    fn set_attributes(&mut self, settings: &str) -> AstResult<()> {
        split_settings(settings)
            .iter()
            .try_for_each(|a| fitschan_set(self, a))
    }

    fn set_attribute(&mut self, name: &str, value: &str) -> AstResult<()> {
        let (assignments, _) = split_setting_c(name, value);
        assignments.iter().try_for_each(|a| fitschan_set(self, a))
    }

    fn get_attribute(&mut self, name: &str) -> AstResult<String> {
        let name = normalise_name(name);
        if name.is_empty() {
            return Err(blank_get("FitsChan"));
        }
        Ok(strip_escapes(&fitschan_get(self, &name)?))
    }

    fn test_attribute(&self, name: &str) -> AstResult<bool> {
        fitschan_test(self, &normalise_name(name))
    }

    fn clear_attributes(&mut self, names: &str) -> AstResult<()> {
        split_names(names)
            .iter()
            .try_for_each(|n| fitschan_clear(self, n))
    }
}

//! Maximum inline extents of [`crate::modal::DIALOG`] panels in logical pixels.
use crate::modal::DIALOG;

pub const SMALL: u32 = DIALOG.small_width as u32;
pub const DEFAULT: u32 = DIALOG.default_width as u32;
pub const MEDIUM: u32 = DIALOG.medium_width as u32;

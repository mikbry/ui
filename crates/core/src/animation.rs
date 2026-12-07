//! Animation primitive re-exports (#425).
//!
//! The canonical `Animation` value type + `advance` driver live in
//! `mikui-runtime` (same reasoning as [`crate::style`]'s own doc: every
//! binding needs to see the identical definition, and `mikui-runtime` is
//! the crate every backend already depends on without pulling in the
//! `Component` trait machinery). This module re-exports them under
//! `mikui_core::animation` so callers reach for the primitive the same way
//! they reach for `platform::PlatformHost` — through `mikui-core` — without
//! duplicating the type here.

pub use mikui_runtime::{
    advance, caret_blink, caret_visible, Animation, Easing, CARET_BLINK_HALF_PERIOD_MS,
};

//! Compatibility re-export (#449).
//!
//! `TextEditState` (caret/selection/IME-composition model, #185) was
//! promoted to `mikui-core`'s shared `headless` module, matching
//! `headless::slider`/`headless::toggle`/`headless::menu_list`'s pattern —
//! it's a sixth interactive primitive identical across backends, so it
//! belongs where every other one of those lives, not wgpu-private. This
//! module stays as a thin re-export so `mikui_graphics::text_edit::TextEditState`
//! (and every existing in-crate `crate::text_edit::TextEditState` call site)
//! keeps resolving unchanged — only the type's canonical home moved, not its
//! API or behavior.
pub use mikui_core::headless::TextEditState;

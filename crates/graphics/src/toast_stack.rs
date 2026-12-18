//! Compatibility path for the shared caller-owned toast lifecycle.
//!
//! [`crate::components::toast_stack`] paints active rows newest first and emits
//! stable [`ToastTarget`] actions. Hosts retain their own expiry timers and feed
//! actions to [`ToastStack::apply`]. Styling remains in [`crate::theme`].

pub use mikui_core::headless::toast::{Toast, ToastId, ToastStack, ToastTarget, HISTORY_CAP};

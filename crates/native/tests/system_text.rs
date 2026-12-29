//! The system's own fonts, asked for real.

#![cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]

/// What [`properties`] asks, and of which backend.
mod api {
    pub use mikui_native::system_text::*;

    /// Fonts that every such system has: no way out for these.
    pub const ALWAYS: &[&str] = if cfg!(target_os = "linux") {
        &[]
    } else {
        &["el", "ru", "he", "ar", "en"]
    };

    /// Whether the machine has a font for all of `text`. macOS always does. A
    /// Windows server image or a Linux system may lack those of some scripts;
    /// what it says it has must then be right.
    pub fn has_font(tag: &str, text: &str) -> bool {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        return __debug_has_font(text, Some(tag));
        #[cfg(target_os = "macos")]
        {
            let _ = (tag, text);
            true
        }
    }
}

#[path = "system_text/properties.rs"]
mod properties;

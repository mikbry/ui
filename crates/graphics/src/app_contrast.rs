//! Opt-in owner-thread contrast selection, independent of platform accessibility.
use super::WgpuApp;
use crate::theme::WgpuTheme;
use mikui_core::error::MikuiError;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContrastMode {
    /// Restore the latest authored light/dark/custom theme exactly.
    #[default]
    Standard,
    High,
}

/// App-local preference for an owner-thread callback/settings control.
/// Applied on the next update/rebuild or owned event-loop tick. Like
/// `request_redraw`, selection does not wake a sleeping loop. No persistence,
/// OS contrast detection, global HUD policy or accessibility adapter is implied.
#[derive(Clone, Debug, Default)]
pub struct ContrastPreference(Rc<Cell<ContrastMode>>);

impl ContrastPreference {
    pub fn mode(&self) -> ContrastMode {
        self.0.get()
    }

    pub fn select(&self, mode: ContrastMode) {
        self.0.set(mode);
    }
}

pub(super) struct Selection {
    pub(super) authored: WgpuTheme,
    preference: ContrastPreference,
    applied: ContrastMode,
}

impl Selection {
    pub(super) fn resolve(&mut self) -> WgpuTheme {
        self.applied = self.preference.mode();
        match self.applied {
            ContrastMode::Standard => self.authored,
            ContrastMode::High => self.authored.with_high_contrast(),
        }
    }
}

impl WgpuApp {
    /// Enable reversible semantic contrast colors for a declarative native app.
    /// Configure once. `set_theme`, `toggle_theme` and System theme updates
    /// continue to update the underlying authored theme while High is selected.
    /// Custom typography/spacing are preserved; explicit node colors, custom
    /// renderers and glass/material colors need application validation.
    pub fn enable_contrast(&mut self, preference: ContrastPreference) -> Result<(), MikuiError> {
        if self.core.is_none() || self.contrast.is_some() {
            return Err(MikuiError::initialization(
                "enable_contrast requires a declarative app configured only once",
            ));
        }
        self.contrast = Some(Selection {
            authored: self.theme,
            preference,
            applied: ContrastMode::Standard,
        });
        self.apply_contrast_preference();
        Ok(())
    }

    pub(super) fn apply_contrast_preference(&mut self) {
        let Some(selection) = self.contrast.as_mut() else {
            return;
        };
        if selection.preference.mode() == selection.applied {
            return;
        }
        let theme = selection.resolve();
        self.apply_resolved_theme(theme);
        self.request_redraw();
    }
}

#[cfg(test)]
#[path = "app_contrast_tests.rs"]
mod tests;

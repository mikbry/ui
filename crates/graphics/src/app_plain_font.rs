//! Opt-in, application-wide native font selection over registered faces.

use super::WgpuApp;
use mikui_core::error::MikuiError;
use mikui_text::FontId;
use std::{cell::Cell, rc::Rc};

/// Application font preference. No preference is installed by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontMode {
    #[default]
    Authored,
    Plain,
}

/// Already registered plain faces. Absent component weights use regular;
/// rich inline styles retain their existing same-family registry lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontFaces {
    pub regular: FontId,
    pub bold: Option<FontId>,
    pub medium: Option<FontId>,
}

/// Owner-thread selection handle for a Button callback or application settings.
///
/// Selection is applied at the next app update/rebuild or owned event-loop
/// tick. Like `WgpuApp::request_redraw`, this does not wake a sleeping loop;
/// use it from an owner-thread event handler. It is local to this app, with
/// no persistence or global/HUD font policy.
#[derive(Clone, Debug, Default)]
pub struct FontPreference(Rc<Cell<FontMode>>);

impl FontPreference {
    pub fn mode(&self) -> FontMode {
        self.0.get()
    }

    pub fn select(&self, mode: FontMode) {
        self.0.set(mode);
    }
}

pub(super) struct Selection {
    authored: [Option<FontId>; 3],
    plain: FontFaces,
    preference: FontPreference,
    applied: FontMode,
}

impl WgpuApp {
    /// Opt a declarative native app into an application-wide plain font.
    /// Captures the current regular/bold/medium choices for exact restoration.
    /// Every supplied face must already expose an SFNT face on this app's
    /// text system; missing/bitmap IDs reject the entire configuration.
    ///
    /// Configure once, after installing the authored text system and weights.
    /// Keep that system and the low-level font setters unchanged thereafter;
    /// use `preference.select` for both directions. No nodes are remounted.
    /// Fixed-size/clipped content still needs adequate authored geometry.
    pub fn enable_plain_font(
        &mut self,
        plain: FontFaces,
        preference: FontPreference,
    ) -> Result<(), MikuiError> {
        if self.core.is_none() || self.plain_font.is_some() {
            return Err(MikuiError::initialization(
                "enable_plain_font requires a declarative app configured only once",
            ));
        }
        let authored = [
            self.slug_font_id,
            self.slug_font_id_bold,
            self.slug_font_id_medium,
        ];
        for id in authored.into_iter().flatten().chain(
            [Some(plain.regular), plain.bold, plain.medium]
                .into_iter()
                .flatten(),
        ) {
            if self.text_system.sfnt_face(id).is_none() {
                return Err(MikuiError::initialization(
                    "enable_plain_font requires registered SFNT faces on the app text system",
                ));
            }
        }
        self.plain_font = Some(Selection {
            authored,
            plain,
            preference,
            applied: FontMode::Authored,
        });
        Ok(())
    }

    pub(super) fn apply_font_preference(&mut self) {
        let Some(selection) = self.plain_font.as_mut() else {
            return;
        };
        let mode = selection.preference.mode();
        if mode == selection.applied {
            return;
        }
        let [regular, bold, medium] = match mode {
            FontMode::Authored => selection.authored,
            FontMode::Plain => [
                Some(selection.plain.regular),
                selection.plain.bold,
                selection.plain.medium,
            ],
        };
        selection.applied = mode;
        // Reuse the existing weight-aware layout/cache seams and renderer API.
        self.set_slug_font_id(regular);
        self.set_slug_font_id_bold(bold);
        self.set_slug_font_id_medium(medium);
        if let Some(state) = self.state.as_mut() {
            state.renderer.set_slug_font(regular);
            state.renderer.set_slug_font_bold(bold);
            state.renderer.set_slug_font_medium(medium);
        }
        if let Some(core) = &self.core {
            core.borrow_mut().tree_mut().mark_dirty();
        }
        self.request_redraw();
    }
}

#[cfg(test)]
#[path = "app_plain_font_tests.rs"]
mod tests;
